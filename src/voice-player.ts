// WebView2 WASAPI 语音队列播放器：替代易受 Windows 传统 MME 驱动影响的 PlaySoundW，
// 兼容蓝牙耳机、USB 声卡与任意采样率输出设备。

export type VoiceAudioPayload = {
  wav_base64: string;
  text: string;
};

/** 保持 1.0 原速播放（由 SAPI 原生高语速切片提速），避免 Web Audio 重采样产生高频电流声。 */
const VOICE_PLAYBACK_RATE = 1.0;

/** 允许的最大语音增益（2.0 = 200%）。 */
export const MAX_VOICE_VOLUME = 2.0;

let audioCtx: AudioContext | null = null;
let currentVolume = 1.0;
const queue: VoiceAudioPayload[] = [];
let playing = false;

/** 设置语音播报音量（0.0 ~ 2.0，超 1.0 时通过 Web Audio GainNode 增益放大）。 */
export function setVoiceVolume(volume: number): void {
  if (!Number.isFinite(volume)) return;
  currentVolume = Math.max(0, Math.min(MAX_VOICE_VOLUME, volume));
}

export function getVoiceVolume(): number {
  return currentVolume;
}

function getAudioContext(): AudioContext | null {
  if (typeof window === "undefined") return null;
  const Ctor = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Ctor) return null;
  if (!audioCtx) {
    audioCtx = new Ctor();
  }
  return audioCtx;
}

function base64ToArrayBuffer(b64: string): ArrayBuffer {
  const binary = atob(b64);
  const len = binary.length;
  const bytes = new Uint8Array(len);
  for (let i = 0; i < len; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes.buffer;
}

async function playWithAudioContext(b64: string): Promise<void> {
  const ctx = getAudioContext();
  if (!ctx) throw new Error("AudioContext unavailable");
  if (ctx.state === "suspended") {
    await ctx.resume();
  }
  const buf = base64ToArrayBuffer(b64);
  const decoded = await ctx.decodeAudioData(buf);
  await new Promise<void>((resolve) => {
    const src = ctx.createBufferSource();
    src.buffer = decoded;
    src.playbackRate.value = VOICE_PLAYBACK_RATE;
    const gain = ctx.createGain();
    gain.gain.value = currentVolume;
    src.connect(gain);
    if (currentVolume > 1) {
      // 超 100% 增益时加一层软限幅器，避免峰值削波爆音。
      const limiter = ctx.createDynamicsCompressor();
      limiter.threshold.value = -1;
      limiter.knee.value = 3;
      limiter.ratio.value = 20;
      limiter.attack.value = 0.001;
      limiter.release.value = 0.05;
      gain.connect(limiter);
      limiter.connect(ctx.destination);
    } else {
      gain.connect(ctx.destination);
    }
    src.onended = () => resolve();
    src.start(0);
  });
}

async function playWithHtmlAudio(b64: string): Promise<void> {
  await new Promise<void>((resolve, reject) => {
    const audio = new Audio(`data:audio/wav;base64,${b64}`);
    audio.playbackRate = VOICE_PLAYBACK_RATE;
    // HTMLAudioElement.volume 仅接受 0.0 ~ 1.0，回退路径做上限钳制以免抛 IndexSizeError。
    audio.volume = Math.min(1, currentVolume);
    audio.onended = () => resolve();
    audio.onerror = () => reject(new Error("HTMLAudio playback failed"));
    const p = audio.play();
    if (p && typeof p.catch === "function") {
      p.catch(reject);
    }
  });
}

async function playOne(payload: VoiceAudioPayload): Promise<void> {
  if (!payload.wav_base64) return;
  try {
    await playWithAudioContext(payload.wav_base64);
  } catch {
    await playWithHtmlAudio(payload.wav_base64);
  }
}

async function drainQueue(): Promise<void> {
  if (playing) return;
  playing = true;
  try {
    while (queue.length > 0) {
      const next = queue.shift()!;
      await playOne(next);
    }
  } finally {
    playing = false;
  }
}

/** 将一条语音加入顺序播报队列（队列过长时自动丢弃最旧一条防堆积）。 */
export function enqueueVoicePayload(payload: VoiceAudioPayload): Promise<void> {
  if (queue.length >= 4) {
    queue.shift();
  }
  queue.push(payload);
  return drainQueue();
}

/** 立即试听一条语音（用于试听按钮，失败会抛出错误给 Toast 展示）。 */
export async function playVoiceNow(payload: VoiceAudioPayload): Promise<void> {
  await playOne(payload);
}
