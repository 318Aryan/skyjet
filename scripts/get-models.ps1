# Downloads the voice models Skyfall uses (about 1 GB) and checks every file against its SHA-256.
#   Parakeet TDT 0.6B v3 (CC BY 4.0), Nemotron 3.5 ASR streaming (OpenMDW 1.1), WeSpeaker ResNet34 (CC BY 4.0), Silero VAD (MIT)
param([string]$Target = (Join-Path $PSScriptRoot '..\models'))
$ErrorActionPreference = 'Stop'
$base = 'https://github.com/k2-fsa/sherpa-onnx/releases/download'
$models = @(
  @{ to = 'silero_vad.onnx'; url = "$base/asr-models/silero_vad.onnx"; sha = '9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6' }
  @{ to = 'speaker.onnx'; url = "$base/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx"; sha = 'ce2c5db3fb2c438f1d58de35577c951bc27ea0d41ef74968de4a480a1a59e39b' }
  @{ to = 'speech'; url = "$base/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2"; sha = '45894326b0394a80b928be7f80dad937e94275acd0ebbd8de356c95f4d539f9d' }
  @{ to = 'hinglish'; url = "$base/asr-models/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-560ms-int8-2026-06-11.tar.bz2"; sha = 'c6bf5e0df765f9d5b43bc9e0536d4b4b3e7d40bdf5ecf13e45f134c51c05ae3a' }
)
New-Item -ItemType Directory -Force $Target | Out-Null
$Target = (Resolve-Path $Target).Path
foreach ($m in $models) {
  $to = Join-Path $Target $m.to
  if (Test-Path $to) { Write-Host "$($m.to): already there"; continue }
  $part = "$to.download"
  & "$env:SystemRoot\System32\curl.exe" -fL --retry 5 -C - -o $part $m.url
  if ($LASTEXITCODE) { throw "download failed: $($m.url)" }
  if ((Get-FileHash $part -Algorithm SHA256).Hash -ne $m.sha) { Remove-Item $part; throw "checksum mismatch, file deleted: $($m.url)" }
  if ($m.url -like '*.tar.bz2') {
    # Unpack beside the target and rename, so an interrupted run never leaves a half-filled model folder.
    $dir = "$to.unpack"
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
    New-Item -ItemType Directory $dir | Out-Null
    & "$env:SystemRoot\System32\tar.exe" -xf $part -C $dir --strip-components 1
    if ($LASTEXITCODE) { throw "could not unpack $part" }
    if (Test-Path "$dir\test_wavs") { Remove-Item -Recurse -Force "$dir\test_wavs" }
    Move-Item $dir $to
    Remove-Item $part
  } else { Move-Item $part $to }
  Write-Host "$($m.to): ready"
}
