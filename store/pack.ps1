# Makes the file to upload to a store: powershell -ExecutionPolicy Bypass -File store\pack.ps1
# The stores give the extension an id of their own, so the "key" stays out. The result is in target\store, which is not committed.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$out = Join-Path $root 'target\store'
$files = Join-Path $out 'files'
if (Test-Path $files) { Remove-Item $files -Recurse -Force }
New-Item -ItemType Directory -Force $files | Out-Null
foreach ($f in git -C $root ls-files extension) { Copy-Item (Join-Path $root $f) $files }

$manifest = Join-Path $files 'manifest.json'
$text = [IO.File]::ReadAllText($manifest) -replace '(?m)^\s*"key":.*\r?\n', ''
[IO.File]::WriteAllText($manifest, $text)
$m = $text | ConvertFrom-Json
if ($m.key) { throw 'The key is still in the manifest.' }
if ($m.description.Length -gt 132) { throw 'The description is longer than 132 characters.' }
foreach ($f in @($m.background.service_worker) + $m.content_scripts.js + $m.icons.PSObject.Properties.Value) { if (-not (Test-Path (Join-Path $files $f))) { throw "$f is missing." } }

$zip = Join-Path $out "skyjet-extension-$($m.version).zip"
Compress-Archive (Join-Path $files '*') $zip -Force
Write-Output $zip
