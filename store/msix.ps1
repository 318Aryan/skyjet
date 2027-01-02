# Packs a built Skyjet for the Microsoft Store: powershell -ExecutionPolicy Bypass -File store\msix.ps1
# Run scripts\build.ps1 first. The Store signs the package itself. The three values come from Partner Center, see STEPS.md.
param([string]$Name = 'Skyjet.Test', [string]$Publisher = 'CN=Skyjet test', [string]$PublisherName = 'Skyjet test')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$root\target" }
$out = "$root\target\store"; $files = "$out\msix"
if (Test-Path $files) { Remove-Item $files -Recurse -Force }
New-Item -ItemType Directory -Force "$files\Assets" | Out-Null
Copy-Item "$target\release\skyjet.exe" $files
Copy-Item "$root\LICENSE" "$files\LICENSE.txt"
Copy-Item "$root\THIRD-PARTY-NOTICES.txt" $files

Add-Type -AssemblyName System.Drawing
$icon = [Drawing.Image]::FromFile("$root\app\icons\icon.png")
$sizes = @{ 'StoreLogo.scale-100' = 50; 'StoreLogo.scale-200' = 100; 'Square150x150Logo.scale-100' = 150; 'Square150x150Logo.scale-200' = 300; 'Square44x44Logo.scale-100' = 44; 'Square44x44Logo.scale-200' = 88 }
foreach ($n in 16, 24, 32, 48, 256) { $sizes["Square44x44Logo.targetsize-${n}_altform-unplated"] = $n }
foreach ($s in $sizes.GetEnumerator()) {
  $b = New-Object Drawing.Bitmap $s.Value, $s.Value
  $g = [Drawing.Graphics]::FromImage($b); $g.InterpolationMode = 'HighQualityBicubic'; $g.PixelOffsetMode = 'HighQuality'
  $g.DrawImage($icon, 0, 0, $s.Value, $s.Value); $g.Dispose()
  $b.Save("$files\Assets\$($s.Key).png"); $b.Dispose()
}
$icon.Dispose()

# The Store allows no version that starts with 0 and keeps the last number for itself, so 0.1.0 becomes 1.1.0.0.
$v = [version][regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), '(?m)^version = "(.+)"').Groups[1].Value
$version = "$($v.Major + 1).$($v.Minor).$($v.Build).0"
$text = [IO.File]::ReadAllText("$PSScriptRoot\AppxManifest.xml")
foreach ($x in @{ '[NAME]' = $Name; '[PUBLISHER]' = $Publisher; '[PUBLISHER NAME]' = $PublisherName; '[VERSION]' = $version }.GetEnumerator()) { $text = $text.Replace($x.Key, [Security.SecurityElement]::Escape($x.Value)) }
[IO.File]::WriteAllText("$files\AppxManifest.xml", $text)

$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $kit) { throw 'Install the Windows SDK first: winget install Microsoft.WindowsSDK.10.0.26100' }
function Run([scriptblock]$step) { & $step | Out-Host; if ($LASTEXITCODE) { throw "failed: $step" } }
$msix = "$out\Skyjet_${version}_x64.msix"
Run { & "$($kit.Directory)\makepri.exe" createconfig /cf "$out\priconfig.xml" /dq en-US /o }
Run { & "$($kit.Directory)\makepri.exe" new /pr $files /cf "$out\priconfig.xml" /mn "$files\AppxManifest.xml" /of "$files\resources.pri" /o }
Run { & $kit pack /d $files /p $msix /o }
Write-Output $msix
