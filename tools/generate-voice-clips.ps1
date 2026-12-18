#requires -Version 5.1
# 离线生成 JJC 实时播报用的短音频切片：
#   10 个团队标点 + data/quickref.json 中的心法名 + 2 个动作短语
# 使用 Windows 内置 System.Speech.Synthesis.SpeechSynthesizer（无需联网、无外部依赖），
# 强制输出 24000Hz / 16-bit / Mono PCM WAV，兼容 src-tauri/src/voice.rs 的 concat_wav_slices。

param(
  [string]$OutDir = "",
  [string]$VoiceName = "",
  [ValidateRange(-10, 10)]
  [int]$Rate = 5
)

$ErrorActionPreference = "Stop"

$scriptDir = if ($PSScriptRoot) { $PSScriptRoot } else { Split-Path -Parent $MyInvocation.MyCommand.Path }
$projectRoot = Split-Path -Parent $scriptDir
$quickrefPath = Join-Path $projectRoot "data\quickref.json"

if ([string]::IsNullOrWhiteSpace($OutDir)) {
  $OutDir = Join-Path $projectRoot "data\voice_clips"
}
$outDirPath = [System.IO.Path]::GetFullPath($OutDir)
if (-not (Test-Path -LiteralPath $quickrefPath -PathType Leaf)) {
  throw "找不到心法表: $quickrefPath"
}

$marks = @(
  "白云", "小剑", "斧头", "钩子", "红鼓",
  "剪刀", "棒槌", "如意", "飞镖", "扇子"
)
$phrases = @("开爆发", "可以抓死")

# 从 data/quickref.json 的键动态读取心法名（当前 25 个），避免硬编码漂移。
$quickrefJson = [System.IO.File]::ReadAllText($quickrefPath, [System.Text.Encoding]::UTF8)
$quickref = $quickrefJson | ConvertFrom-Json
$classNames = New-Object System.Collections.Generic.List[string]
foreach ($prop in $quickref.PSObject.Properties) {
  if (-not [string]::IsNullOrWhiteSpace($prop.Name)) {
    $classNames.Add($prop.Name)
  }
}
if ($classNames.Count -eq 0) {
  throw "data/quickref.json 中没有读取到任何心法名"
}

$clips = New-Object System.Collections.Generic.List[string]
$seen = @{}
$invalidChars = [System.IO.Path]::GetInvalidFileNameChars()

function Add-Clip {
  param([string]$Text, [string]$Source)
  if ([string]::IsNullOrWhiteSpace($Text)) { throw "词条为空（$Source）" }
  if ($Text.IndexOfAny($invalidChars) -ge 0) { throw "词条包含非法文件名: $Text（$Source）" }
  if ($seen.ContainsKey($Text)) { throw "词条重复: $Text（$Source）" }
  $seen[$Text] = $true
  $clips.Add($Text)
}

foreach ($mark in $marks) { Add-Clip $mark "团队标点" }
foreach ($className in $classNames) { Add-Clip $className "心法名" }
foreach ($phrase in $phrases) { Add-Clip $phrase "动作短语" }

function Get-PcmWavInfo {
  param([string]$Path)
  $bytes = [System.IO.File]::ReadAllBytes($Path)
  if ($bytes.Length -lt 12) { throw "WAV 文件过短: $Path" }
  $ascii = [System.Text.Encoding]::ASCII
  if ($ascii.GetString($bytes, 0, 4) -ne "RIFF" -or $ascii.GetString($bytes, 8, 4) -ne "WAVE") {
    throw "不是有效的 RIFF/WAVE 文件: $Path"
  }

  $fmtTag = 0
  $channels = 0
  $sampleRate = 0
  $bitsPerSample = 0
  $dataBytes = 0
  $offset = 12

  while ($offset + 8 -le $bytes.Length) {
    $chunkId = $ascii.GetString($bytes, $offset, 4)
    $chunkSize = [long][BitConverter]::ToUInt32($bytes, $offset + 4)
    $payloadStart = $offset + 8
    $payloadEnd = [long]$payloadStart + $chunkSize
    if ($payloadEnd -gt $bytes.Length) { $payloadEnd = $bytes.Length }

    if ($chunkId -eq "fmt " -and ($payloadEnd - $payloadStart) -ge 16) {
      $fmtTag = [BitConverter]::ToUInt16($bytes, $payloadStart)
      $channels = [BitConverter]::ToUInt16($bytes, $payloadStart + 2)
      $sampleRate = [BitConverter]::ToUInt32($bytes, $payloadStart + 4)
      $bitsPerSample = [BitConverter]::ToUInt16($bytes, $payloadStart + 14)
    } elseif ($chunkId -eq "data") {
      $dataBytes += [int]($payloadEnd - $payloadStart)
    }

    $nextOffset = [long]$payloadStart + $chunkSize + ($chunkSize % 2)
    if ($nextOffset -gt [long]$bytes.Length) { break }
    $offset = [int]$nextOffset
  }

  return [pscustomobject]@{
    FormatTag = $fmtTag
    Channels = $channels
    SampleRate = $sampleRate
    BitsPerSample = $bitsPerSample
    DataBytes = $dataBytes
  }
}

function Assert-VoiceWav {
  param([string]$Path)
  $info = Get-PcmWavInfo -Path $Path
  if (
    $info.FormatTag -ne 1 -or
    $info.Channels -ne 1 -or
    $info.SampleRate -ne 24000 -or
    $info.BitsPerSample -ne 16 -or
    $info.DataBytes -le 0
  ) {
    throw ("WAV 格式不符合 24000Hz/16-bit/Mono PCM: {0} (format={1}, channels={2}, rate={3}, bits={4}, dataBytes={5})" -f `
      $Path, $info.FormatTag, $info.Channels, $info.SampleRate, $info.BitsPerSample, $info.DataBytes)
  }
}

Add-Type -AssemblyName System.Speech
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
try {
  $installedVoices = @($synth.GetInstalledVoices() | Where-Object { $_.Enabled })
  if ($installedVoices.Count -eq 0) {
    throw "未找到已启用的 Windows SAPI 语音，无法离线合成语音切片。"
  }

  $chosenVoice = $null
  if (-not [string]::IsNullOrWhiteSpace($VoiceName)) {
    $chosenVoice = @($installedVoices | Where-Object { $_.VoiceInfo.Name -eq $VoiceName }) | Select-Object -First 1
    if ($null -eq $chosenVoice) {
      $available = ($installedVoices | ForEach-Object { "{0} ({1})" -f $_.VoiceInfo.Name, $_.VoiceInfo.Culture.Name }) -join "、"
      throw "指定的语音不存在或未启用: $VoiceName；可用语音: $available"
    }
  } else {
    $chosenVoice = @($installedVoices | Where-Object { $_.VoiceInfo.Culture.Name -eq "zh-CN" }) | Select-Object -First 1
    if ($null -eq $chosenVoice) {
      $chosenVoice = @($installedVoices | Where-Object { $_.VoiceInfo.Culture.Name -like "zh-*" }) | Select-Object -First 1
    }
    if ($null -eq $chosenVoice) {
      $chosenVoice = $installedVoices[0]
      Write-Warning ("未检测到中文语音，回退使用 {0} ({1})；中文发音可能不准确。" -f $chosenVoice.VoiceInfo.Name, $chosenVoice.VoiceInfo.Culture.Name)
    }
  }

  $synth.SelectVoice($chosenVoice.VoiceInfo.Name)
  $synth.Rate = $Rate
  $synth.Volume = 100

  [void][System.IO.Directory]::CreateDirectory($outDirPath)
  $audioFormat = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(
    24000,
    [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
    [System.Speech.AudioFormat.AudioChannel]::Mono
  )

  Write-Host ("语音: {0} ({1})" -f $chosenVoice.VoiceInfo.Name, $chosenVoice.VoiceInfo.Culture.Name)
  Write-Host ("输出目录: {0}" -f $outDirPath)
  Write-Host ("待生成: 团队标点 {0} + 心法名 {1} + 动作短语 {2} = {3} 个切片" -f $marks.Count, $classNames.Count, $phrases.Count, $clips.Count)

  $index = 0
  foreach ($clip in $clips) {
    $index += 1
    $wavPath = Join-Path $outDirPath ($clip + ".wav")
    try {
      $synth.SetOutputToWaveFile($wavPath, $audioFormat)
      $synth.Speak($clip)
    } finally {
      try { $synth.SetOutputToNull() } catch { }
    }
    Assert-VoiceWav -Path $wavPath
    Write-Host ("  [{0}/{1}] {2}.wav" -f $index, $clips.Count, $clip)
  }
} finally {
  if ($null -ne $synth) {
    $synth.Dispose()
  }
}

Write-Host ""
Write-Host ("完成：已生成 {0} 个语音切片，格式均为 24000Hz / 16-bit / Mono PCM WAV（兼容 voice.rs concat_wav_slices）。" -f $clips.Count)
