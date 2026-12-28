# Builds the Windows installer from source: powershell -ExecutionPolicy Bypass -File scripts\build.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$missing = @(
  @('cargo', 'Rust: winget install Rustlang.Rustup'),
  @('node', 'Node.js 22 or newer: winget install OpenJS.NodeJS.LTS'),
  @('pnpm', 'pnpm: winget install pnpm.pnpm')
) | Where-Object { -not (Get-Command $_[0] -ErrorAction SilentlyContinue) } | ForEach-Object { $_[1] }
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (-not (Test-Path $vswhere) -or -not (& $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)) {
  $missing = @($missing) + 'Visual Studio Build Tools with "Desktop development with C++": https://visualstudio.microsoft.com/visual-cpp-build-tools/'
}
if ($missing) { Write-Host "Install these first, then open a new terminal:`n  $($missing -join "`n  ")"; exit 1 }

function Run([scriptblock]$step) { & $step; if ($LASTEXITCODE) { throw "failed: $step" } }
# Keeps this computer's folder names out of the program.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$root=skyfall" -join [char]0x1f
Push-Location "$root\app"
try {
  Run { pnpm --dir "$root\ui" install --frozen-lockfile }
  Run { node "$root\scripts\notices.mjs" }
  Run { & "$root\ui\node_modules\.bin\tauri.cmd" build -- --locked }
} finally { Pop-Location }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$root\target" }
Get-ChildItem "$target\release\bundle\nsis\*-setup.exe" | ForEach-Object { "$($_.FullName)`n$([math]::Round($_.Length / 1MB)) MB, SHA-256 $((Get-FileHash $_ -Algorithm SHA256).Hash)" }
