# Runs the live exam with a given Skyjet and puts everything back. Leave the PC alone meanwhile: a touch ends it.
param([Parameter(Mandatory)][string]$Exe, [string]$Heard, [string]$Out, [int]$Rounds = 1, [string]$Only = '')
$ErrorActionPreference = 'Stop'; Set-Location $PSScriptRoot
$db = "$env:LOCALAPPDATA\app.skyfall.desktop\skyfall.db"
# With "Never ask" on, nothing would stand between a mistake and a real send. It is put back at the end.
$set = 'import sqlite3,json,sys;c=sqlite3.connect(sys.argv[1]);s=json.loads(c.execute("select json from settings where id=1").fetchone()[0]);print(s["allow_all"]);s["allow_all"]=sys.argv[2]=="True";c.execute("update settings set json=? where id=1",[json.dumps(s,ensure_ascii=False)]);c.commit()'
function Stop-App { Get-Process skyjet*, skyfall* -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1 }
Stop-App; $before = python -I -c $set $db False
try {
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333 --remote-allow-origins=*'
  Start-Process $Exe; Start-Sleep 7
  node exam.mjs $Out $Heard $Rounds $Only
} finally {
  Stop-App; $null = python -I -c $set $db $before
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $null; Start-Process $Exe
}
