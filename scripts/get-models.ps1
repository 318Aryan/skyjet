# For developers: downloads the speech models listed in models.json (about 550 MB) and checks their SHA-256.
# The app does the same by itself during setup.
param([string]$Target = (Join-Path $PSScriptRoot '..\models'))
$ErrorActionPreference = 'Stop'
$models = Get-Content (Join-Path $PSScriptRoot 'models.json') -Raw | ConvertFrom-Json
New-Item -ItemType Directory -Force $Target | Out-Null
$Target = (Resolve-Path $Target).Path
foreach ($m in $models) {
  $to = Join-Path $Target $m.to
  if (Test-Path $to) { Write-Host "$($m.to): already there"; continue }
  $part = "$to.download"
  & "$env:SystemRoot\System32\curl.exe" -fL --retry 5 -C - -o $part $m.url
  if ($LASTEXITCODE) { throw "download failed: $($m.url)" }
  if ((Get-FileHash $part -Algorithm SHA256).Hash -ne $m.sha256) { Remove-Item $part; throw "checksum mismatch, file deleted: $($m.url)" }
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
  } elseif ($m.url -like '*.gz') {
    $from = New-Object IO.Compression.GZipStream ([IO.File]::OpenRead($part)), ([IO.Compression.CompressionMode]::Decompress)
    $into = [IO.File]::Create("$to.unpack")
    try { $from.CopyTo($into) } finally { $into.Dispose(); $from.Dispose() }
    Move-Item -Force "$to.unpack" $to
    Remove-Item $part
  } else { Move-Item $part $to }
  Write-Host "$($m.to): ready"
}
