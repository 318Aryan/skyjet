# Runs the live exam with a given Skyjet and puts everything back. Leave the PC alone meanwhile: a touch ends it.
param([Parameter(Mandatory)][string]$Exe, [string]$Heard = '-', [string]$Out, [int]$Rounds = 1, [string[]]$Only = '', [string]$Tasks = 'tasks.mjs')
$ErrorActionPreference = 'Stop'; Set-Location $PSScriptRoot
$db = "$env:LOCALAPPDATA\app.skyfall.desktop\skyfall.db"
# With "Never ask" on, nothing would stand between a mistake and a real send. It is put back at the end.
function Stop-App { Get-Process skyjet*, skyfall* -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1 }
Stop-App; $before = python -I never_ask.py $db False
if ($before -notin 'True', 'False') { Start-Process $Exe; throw 'The settings could not be changed, so nothing was run' }
try {
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333 --remote-allow-origins=*'
  $env:SKYJET_EXAM = '1'
  Start-Process $Exe; Start-Sleep 7
  # Windows PowerShell leaves empty words out.
  $all = ($Only -join ','); if (-not $all) { $all = (0..199) -join ',' }
  node exam.mjs $Out $Heard $Rounds $all $Tasks
} finally {
  Stop-App; $null = python -I never_ask.py $db $before
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $env:SKYJET_EXAM = $null; Start-Process $Exe
}
