use crate::buff_tracker::{AlertKind, VoiceAlert};
use std::collections::{HashMap, VecDeque};
use std::path::Path;

/// 过期播报丢弃阈值（毫秒）：排队超过 1.5s 的旧提示直接丢弃，避免播报滞后误导实战。
pub const STALE_ALERT_MS: u64 = 1_500;

/// 两个短音频切片之间插入的静音间隔（毫秒）。裁剪首尾静音后保留极短过渡，使整句紧凑迅速。
const GAP_SILENCE_MS: u32 = 0;

/// 首尾静音裁剪的幅值阈值（16-bit PCM 满量程 32767，350 约 1%）。
const SILENCE_THRESHOLD_PCM16: i16 = 350;

/// 裁剪后在每段首尾保留的极短平滑余量（毫秒），防止爆音或切掉辅音开头。
const TRIM_EDGE_PAD_MS: u32 = 8;

/// 每段切片首尾施加的线性淡入淡出时长（毫秒），消除拼接处波形跳变咔哒声。
const EDGE_FADE_MS: u32 = 5;

/// 优先级语音播报队列（Burst 高于 Catchable，自动丢弃过期事件与同槽同类型重复项）。
#[derive(Debug, Default)]
pub struct AlertQueue {
    items: VecDeque<VoiceAlert>,
}

impl AlertQueue {
    pub fn push(&mut self, alert: VoiceAlert) {
        // 队列里若已有同目标同类型未播报项，直接刷新时间戳避免重复排队。
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|a| a.slot == alert.slot && a.kind == alert.kind)
        {
            existing.timestamp_ms = alert.timestamp_ms;
            existing.target_label = alert.target_label;
            return;
        }
        // 高优先级（Burst）插队到低优先级（Catchable）前面。
        if alert.kind == AlertKind::Burst {
            let pos = self
                .items
                .iter()
                .position(|a| a.kind.priority() < alert.kind.priority())
                .unwrap_or(self.items.len());
            self.items.insert(pos, alert);
        } else {
            self.items.push_back(alert);
        }
    }

    /// 弹出下一条未过期的播报事件。
    pub fn pop_fresh(&mut self, now_ms: u64) -> Option<VoiceAlert> {
        while let Some(item) = self.items.pop_front() {
            if now_ms.saturating_sub(item.timestamp_ms) <= STALE_ALERT_MS {
                return Some(item);
            }
        }
        None
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// 解析标准 16-bit PCM WAV 的格式信息与原始 PCM 载荷。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WavPcm<'a> {
    channels: u16,
    sample_rate: u32,
    bits_per_sample: u16,
    data: &'a [u8],
}

fn parse_wav_pcm(bytes: &[u8]) -> Result<WavPcm<'_>, String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("不是有效的 RIFF/WAVE 音频".into());
    }
    let mut offset = 12usize;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut audio_format = 0u16;
    let mut data_slice: Option<&[u8]> = None;

    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_size = u32::from_le_bytes(
            bytes[offset + 4..offset + 8]
                .try_into()
                .map_err(|_| "WAV chunk 头损坏")?,
        ) as usize;
        let payload_start = offset + 8;
        let payload_end = payload_start.saturating_add(chunk_size).min(bytes.len());

        if chunk_id == b"fmt " && payload_end - payload_start >= 16 {
            audio_format = u16::from_le_bytes([bytes[payload_start], bytes[payload_start + 1]]);
            channels = u16::from_le_bytes([bytes[payload_start + 2], bytes[payload_start + 3]]);
            sample_rate = u32::from_le_bytes(
                bytes[payload_start + 4..payload_start + 8]
                    .try_into()
                    .unwrap(),
            );
            bits_per_sample =
                u16::from_le_bytes([bytes[payload_start + 14], bytes[payload_start + 15]]);
        } else if chunk_id == b"data" {
            data_slice = Some(&bytes[payload_start..payload_end]);
        }

        // RIFF chunk 按偶数字节对齐。
        offset = payload_start.saturating_add(chunk_size + (chunk_size % 2));
    }

    if audio_format != 1 {
        return Err(format!("仅支持未压缩 PCM WAV (format=1)，实际为 {audio_format}"));
    }
    if channels == 0 || sample_rate == 0 || bits_per_sample == 0 {
        return Err("WAV fmt 信息不完整".into());
    }
    let data = data_slice.ok_or_else(|| "WAV 缺少 data chunk".to_string())?;
    Ok(WavPcm {
        channels,
        sample_rate,
        bits_per_sample,
        data,
    })
}

/// 裁剪 16-bit PCM 首尾静音（消除 SAPI 语音切片自带的 200~400ms 前后空白），
/// 让拼接后的「白云开爆发」紧凑连贯。
fn trim_pcm16_silence(pcm: &[u8], sample_rate: u32, channels: u16, bits_per_sample: u16) -> &[u8] {
    if bits_per_sample != 16 || channels == 0 {
        return pcm;
    }
    let frame_bytes = channels as usize * 2;
    let total_frames = pcm.len() / frame_bytes;
    if total_frames == 0 {
        return pcm;
    }

    let is_loud_frame = |frame_idx: usize| -> bool {
        let base = frame_idx * frame_bytes;
        for ch in 0..channels as usize {
            let off = base + ch * 2;
            let sample = i16::from_le_bytes([pcm[off], pcm[off + 1]]);
            if sample.saturating_abs() >= SILENCE_THRESHOLD_PCM16 {
                return true;
            }
        }
        false
    };

    let Some(first_loud) = (0..total_frames).find(|&i| is_loud_frame(i)) else {
        return pcm;
    };
    let last_loud = (0..total_frames)
        .rev()
        .find(|&i| is_loud_frame(i))
        .unwrap_or(first_loud);

    let pad_frames = (sample_rate as u64 * TRIM_EDGE_PAD_MS as u64 / 1000) as usize;
    let start_frame = first_loud.saturating_sub(pad_frames);
    let end_frame = (last_loud + 1 + pad_frames).min(total_frames);
    &pcm[start_frame * frame_bytes..end_frame * frame_bytes]
}

/// 对单段 16-bit PCM 首尾施加短线性淡入淡出，确保边界幅值平滑归零，消除拼接爆音。
fn append_with_pcm16_edge_fade(
    out: &mut Vec<u8>,
    pcm: &[u8],
    sample_rate: u32,
    channels: u16,
    bits_per_sample: u16,
) {
    if bits_per_sample != 16 || channels == 0 {
        out.extend_from_slice(pcm);
        return;
    }
    let frame_bytes = channels as usize * 2;
    let total_frames = pcm.len() / frame_bytes;
    let fade_frames = ((sample_rate as u64 * EDGE_FADE_MS as u64 / 1000) as usize)
        .min(total_frames / 2);

    if fade_frames == 0 {
        out.extend_from_slice(pcm);
        return;
    }

    let start_offset = out.len();
    out.extend_from_slice(pcm);
    let buf = &mut out[start_offset..];

    for frame_idx in 0..fade_frames {
        let gain = (frame_idx as f32) / (fade_frames as f32);
        let head_base = frame_idx * frame_bytes;
        let tail_base = (total_frames - 1 - frame_idx) * frame_bytes;
        for ch in 0..channels as usize {
            let h_off = head_base + ch * 2;
            let h_sample = i16::from_le_bytes([buf[h_off], buf[h_off + 1]]);
            let h_scaled = (h_sample as f32 * gain).round() as i16;
            buf[h_off..h_off + 2].copy_from_slice(&h_scaled.to_le_bytes());

            let t_off = tail_base + ch * 2;
            let t_sample = i16::from_le_bytes([buf[t_off], buf[t_off + 1]]);
            let t_scaled = (t_sample as f32 * gain).round() as i16;
            buf[t_off..t_off + 2].copy_from_slice(&t_scaled.to_le_bytes());
        }
    }
}

/// 将多段同格式 PCM WAV 在内存中无损拼接为单个完整 WAV 字节流（自动裁剪首尾静音并加淡入淡出）。
pub fn concat_wav_slices(slices: &[&[u8]]) -> Result<Vec<u8>, String> {
    if slices.is_empty() {
        return Err("音频切片列表为空".into());
    }
    let parsed: Vec<WavPcm<'_>> = slices
        .iter()
        .map(|s| parse_wav_pcm(s))
        .collect::<Result<Vec<_>, _>>()?;

    let first = parsed[0];
    for p in &parsed[1..] {
        if p.channels != first.channels
            || p.sample_rate != first.sample_rate
            || p.bits_per_sample != first.bits_per_sample
        {
            return Err("待拼接的 WAV 采样率/声道/位深不一致".into());
        }
    }

    let trimmed_chunks: Vec<&[u8]> = parsed
        .iter()
        .map(|p| trim_pcm16_silence(p.data, p.sample_rate, p.channels, p.bits_per_sample))
        .collect();

    let bytes_per_sample = (first.bits_per_sample / 8) as usize;
    let block_align = first.channels as usize * bytes_per_sample;
    let gap_frames = (first.sample_rate as u64 * GAP_SILENCE_MS as u64 / 1000) as usize;
    let gap_bytes = gap_frames * block_align;

    let total_data_len: usize = trimmed_chunks.iter().map(|c| c.len()).sum::<usize>()
        + gap_bytes * trimmed_chunks.len().saturating_sub(1);
    let byte_rate = first.sample_rate * (block_align as u32);

    let mut out = Vec::with_capacity(44 + total_data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + total_data_len) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");

    // fmt chunk
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&first.channels.to_le_bytes());
    out.extend_from_slice(&first.sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&(block_align as u16).to_le_bytes());
    out.extend_from_slice(&first.bits_per_sample.to_le_bytes());

    // data chunk
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(total_data_len as u32).to_le_bytes());
    for (idx, chunk) in trimmed_chunks.iter().enumerate() {
        if idx > 0 && gap_bytes > 0 {
            out.resize(out.len() + gap_bytes, 0);
        }
        append_with_pcm16_edge_fade(
            &mut out,
            chunk,
            first.sample_rate,
            first.channels,
            first.bits_per_sample,
        );
    }

    Ok(out)
}

/// 内存缓存的本地语音切片库（键为中文词条，如 `"白云"`、`"藏剑"`、`"开爆发"`、`"可以抓死"`）。
#[derive(Debug, Default)]
pub struct VoiceClipBank {
    clips: HashMap<String, Vec<u8>>,
}

impl VoiceClipBank {
    /// 从目录加载所有 `.wav` 切片，文件名（去扩展名）作为词条键。
    pub fn load_dir(dir: &Path) -> Result<Self, String> {
        let mut bank = Self::default();
        if !dir.is_dir() {
            return Ok(bank);
        }
        let entries = std::fs::read_dir(dir)
            .map_err(|e| format!("读取语音切片目录失败 ({}): {e}", dir.display()))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("wav") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if let Ok(bytes) = std::fs::read(&path) {
                        bank.clips.insert(stem.to_string(), bytes);
                    }
                }
            }
        }
        Ok(bank)
    }

    pub fn insert(&mut self, key: impl Into<String>, wav: Vec<u8>) {
        self.clips.insert(key.into(), wav);
    }

    /// 将一条 `VoiceAlert` 拼接为完整 WAV 字节流（`[target_label] + [action_phrase]`）。
    pub fn synthesize_alert(&self, alert: &VoiceAlert) -> Result<Vec<u8>, String> {
        let target = self
            .clips
            .get(&alert.target_label)
            .ok_or_else(|| format!("缺少目标语音切片: {}", alert.target_label))?;
        let action = self
            .clips
            .get(alert.kind.phrase())
            .ok_or_else(|| format!("缺少动作语音切片: {}", alert.kind.phrase()))?;
        concat_wav_slices(&[target.as_slice(), action.as_slice()])
    }
}

/// 使用 Windows 原生 `PlaySoundW` 直接播放内存 WAV（零额外音频依赖，低延迟）。
#[cfg(target_os = "windows")]
pub fn play_wav_memory_sync(wav_bytes: &[u8]) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

    let ok = unsafe {
        PlaySoundW(
            PCWSTR(wav_bytes.as_ptr() as *const u16),
            None,
            SND_MEMORY | SND_SYNC | SND_NODEFAULT,
        )
    };
    if ok.as_bool() {
        Ok(())
    } else {
        Err("PlaySoundW 播放失败".into())
    }
}

#[cfg(not(target_os = "windows"))]
pub fn play_wav_memory_sync(_wav_bytes: &[u8]) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_wav(pcm_samples: &[i16]) -> Vec<u8> {
        let data_len = (pcm_samples.len() * 2) as u32;
        let mut buf = Vec::with_capacity(44 + data_len as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_len).to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // mono
        buf.extend_from_slice(&24_000u32.to_le_bytes());
        buf.extend_from_slice(&48_000u32.to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_len.to_le_bytes());
        for s in pcm_samples {
            buf.extend_from_slice(&s.to_le_bytes());
        }
        buf
    }

    #[test]
    fn concat_wav_merges_two_clips_with_silence_gap() {
        // 含首尾大段静音的切片应被自动裁剪，仅保留有效语音与极短边沿余量。
        let mut s1 = vec![0i16; 1000];
        s1.extend_from_slice(&[1000, 2000, 3000]);
        s1.extend(std::iter::repeat(0i16).take(1000));
        let mut s2 = vec![0i16; 1000];
        s2.extend_from_slice(&[4000, 5000]);
        s2.extend(std::iter::repeat(0i16).take(1000));

        let a = make_test_wav(&s1);
        let b = make_test_wav(&s2);
        let merged = concat_wav_slices(&[&a, &b]).unwrap();
        let parsed = parse_wav_pcm(&merged).unwrap();
        assert_eq!(parsed.sample_rate, 24_000);
        // 裁剪后远小于未裁剪的 (2003 + 2002) * 2 = 8010 字节
        assert!(parsed.data.len() < 2000, "expected trimmed len < 2000, got {}", parsed.data.len());
        assert!(parsed.data.len() >= (3 + 2) * 2);
    }

    #[test]
    fn alert_queue_prioritizes_burst_and_drops_stale() {
        let mut q = AlertQueue::default();
        q.push(VoiceAlert {
            slot: 0,
            target_label: "白云".into(),
            kind: AlertKind::Catchable,
            timestamp_ms: 1000,
        });
        q.push(VoiceAlert {
            slot: 1,
            target_label: "小剑".into(),
            kind: AlertKind::Burst,
            timestamp_ms: 1100,
        });

        let first = q.pop_fresh(1200).unwrap();
        assert_eq!(first.kind, AlertKind::Burst);
        assert_eq!(first.target_label, "小剑");

        // 超过 STALE_ALERT_MS 后旧抓死事件被丢弃
        assert!(q.pop_fresh(3000).is_none());
    }

    #[test]
    fn real_voice_clip_bank_synthesizes_alerts() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("data")
            .join("voice_clips");
        if !dir.is_dir() {
            return;
        }
        let bank = VoiceClipBank::load_dir(&dir).expect("load real voice clips");
        assert!(bank.clips.len() >= 37, "expected >=37 clips, got {}", bank.clips.len());

        let burst = VoiceAlert {
            slot: 0,
            target_label: "白云".into(),
            kind: AlertKind::Burst,
            timestamp_ms: 1000,
        };
        let wav1 = bank.synthesize_alert(&burst).expect("synthesize 白云 开爆发");
        assert!(parse_wav_pcm(&wav1).is_ok());

        let catch = VoiceAlert {
            slot: 1,
            target_label: "藏剑".into(),
            kind: AlertKind::Catchable,
            timestamp_ms: 1000,
        };
        let wav2 = bank.synthesize_alert(&catch).expect("synthesize 藏剑 可以抓死");
        assert!(parse_wav_pcm(&wav2).is_ok());
    }
}
