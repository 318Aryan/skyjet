# Installs, starts and removes Skyjet as a new user would, with its own empty data folder.
#   -Models also downloads the speech models through the app (about 1 GB).
param([Parameter(Mandatory)][string]$Installer, [switch]$Models, [string]$Work = (Join-Path $env:TEMP "skyfall-install-test-$PID"))
$ErrorActionPreference = 'Stop'
if (Get-Process skyjet*, skyfall* -ErrorAction SilentlyContinue) { throw 'Skyjet is running. Quit it first' }
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Skyjet'
if (Test-Path $uninstall) { throw 'Skyjet is already installed. This test would remove it' }
# The uninstaller leaves this on purpose: where to install next time.
$memory = 'HKCU:\Software\Skyjet contributors\Skyjet'; $before = (Get-ItemProperty $memory -ErrorAction SilentlyContinue).'(default)'
New-Item -ItemType Directory -Force $Work | Out-Null
$app = Join-Path $Work 'app'; $failed = 0
function Check($name, $ok, $more = '') { if ($ok) { "PASS $name $more" } else { "FAIL $name $more"; $script:failed++ } }
Add-Type -Namespace Win -Name Api -MemberDefinition '[DllImport("user32", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t); [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr h);'
# A page also answers while its window is hidden, so the window itself is looked at.
function Visible($title) { for ($i = 0; $i -lt 50; $i++) { if ([Win.Api]::IsWindowVisible([Win.Api]::FindWindow('Tauri Window', $title))) { return $true }; Start-Sleep -Milliseconds 100 }; $false }
$port = '--remote-debugging-port=9334'
# WebView2 ignores the variable below when it runs as administrator, as on GitHub's machines. It still reads this policy.
$policy = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments'; $newKey = $false
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
$p = $null
try {
  $t = Get-Date
  # NSIS wants /D last and unquoted.
  $i = Start-Process $Installer "/S /D=$app" -Wait -PassThru
  Check 'silent install' ($i.ExitCode -eq 0 -and (Test-Path "$app\skyjet.exe")) "$([int]((Get-Date) - $t).TotalSeconds) s"
  Check 'licence files are installed' ((Test-Path "$app\LICENSE.txt") -and (Test-Path "$app\THIRD-PARTY-NOTICES.txt"))
  Check 'listed in Windows apps' (Test-Path $uninstall)
  $env:SKYFALL_DATA_DIR = "$Work\data"; $env:WEBVIEW2_USER_DATA_FOLDER = "$Work\web"
  # A new user has neither developer tools nor Claude Code on the PATH.
  $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $port
  if ($admin) {
    if (-not (Test-Path $policy)) { New-Item -Force $policy | Out-Null; $newKey = $true }
    Set-ItemProperty $policy 'skyjet.exe' $port
  }
  $t = Get-Date
  $p = Start-Process "$app\skyjet.exe" -PassThru
  $page = $null
  while (-not $page -and ((Get-Date) - $t).TotalSeconds -lt 60) {
    Start-Sleep -Milliseconds 300
    try { $page = Invoke-RestMethod http://127.0.0.1:9334/json | ForEach-Object { $_ } | Where-Object { $_.url -like '*w=setup*' } | Select-Object -First 1 } catch { }
  }
  Check 'first start opens setup' ($null -ne $page) "$([math]::Round(((Get-Date) - $t).TotalSeconds, 1)) s"
  Check 'the setup window is on the screen' (Visible 'Set up Skyjet')
  if ($page) {
    $ws = New-Object Net.WebSockets.ClientWebSocket
    $none = [Threading.CancellationToken]::None
    $ws.ConnectAsync([uri]$page.webSocketDebuggerUrl, $none).Wait()
    $script:id = 0
    function Js($code) {
      $script:id++
      $m = @{ id = $script:id; method = 'Runtime.evaluate'; params = @{ expression = "(async()=>{$code})()"; awaitPromise = $true; returnByValue = $true } } | ConvertTo-Json -Depth 5 -Compress
      $ws.SendAsync([ArraySegment[byte]][Text.Encoding]::UTF8.GetBytes($m), 'Text', $true, $none).Wait()
      $buf = New-Object byte[] 65536; $text = ''
      do { $r = $ws.ReceiveAsync([ArraySegment[byte]]$buf, $none).Result; $text += [Text.Encoding]::UTF8.GetString($buf, 0, $r.Count) } until ($r.EndOfMessage)
      ($text | ConvertFrom-Json).result.result.value
    }
    function Call($cmd, $arg = '{}') { Js "return JSON.stringify(await window.__TAURI_INTERNALS__.invoke('$cmd',$arg))" | ConvertFrom-Json }
    # Presses a button as the user would, if one is given, and waits for the page with this heading.
    function Page($heading, $press = '') {
      Js "const h=()=>document.querySelector('h1 .sr')?.textContent,b=[...document.querySelectorAll('button')].find(b=>'$press'&&b.textContent.trim()==='$press');if('$press'&&!b)return 'no button $press | '+h();b?.click();for(let i=0;i<50&&h()!=='$heading';i++)await new Promise(r=>setTimeout(r,100));await new Promise(r=>setTimeout(r,600));return h()+' | '+(document.querySelector('.error')?.textContent??'')"
    }
    $h = Page 'Say it. Skyjet does it.'
    Check 'welcome page is shown' ($h -eq 'Say it. Skyjet does it. | ') $h
    $s = Call 'setup_status'
    Check 'asks for the voice models' ($s.required_bytes -gt 400MB)
    foreach ($n in @('Listening', 'Get started', 'How should it listen?'), @('AI', 'Continue without voice', 'Give it a brain'), @('Extension', 'Continue', 'Faster in your browser'), @('Try', 'Continue', 'Now for real')) {
      $h = Page $n[2] $n[1]
      Check "page $($n[0]) opens without an error" ($h -eq "$($n[2]) | ") $h
    }
    if ($Models) {
      $t = Get-Date
      $null = Call 'download_models' '{optional:true}'
      do { Start-Sleep 2; $s = Call 'setup_status' } while (($s.download.active -or (-not $s.voice.ready -and -not $s.voice.error)) -and ((Get-Date) - $t).TotalMinutes -lt 20)
      Check 'models download and voice starts' $s.voice.ready "$([int]((Get-Date) - $t).TotalSeconds) s $($s.download.error) $($s.voice.error)"
    }
    $null = Js "[...document.querySelectorAll('button')].find(b=>b.textContent==='Skip').click()"
    Check 'the bar opens after setup' (Visible 'Skyjet')
    $left = Invoke-RestMethod http://127.0.0.1:9334/json | ForEach-Object { $_.url }
    Check 'setup is closed' (($left -like '*w=bar*') -and -not ($left -like '*w=setup*')) "$left"
  }
  Check 'still running' (-not $p.HasExited)
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process $p -Force; Start-Sleep 2 }
  if (Test-Path "$Work\data\skyfall.log") { Get-Content "$Work\data\skyfall.log" -Tail 5 }
  if (Test-Path "$app\uninstall.exe") {
    Start-Process "$app\uninstall.exe" "/S _?=$app" -Wait
    Check 'uninstall removes the program' (-not (Test-Path "$app\skyjet.exe") -and -not (Test-Path $uninstall))
  }
  if ($newKey) { Remove-Item $policy } elseif ($admin) { Remove-ItemProperty $policy 'skyjet.exe' -ErrorAction SilentlyContinue }
  if ($before) { Set-Item $memory $before }
  elseif (Test-Path $memory) {
    Remove-Item $memory
    if (-not (Get-ChildItem (Split-Path $memory))) { Remove-Item (Split-Path $memory) }
  }
  Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue
  Check 'nothing is left behind' (-not (Test-Path $Work) -and ($before -or -not (Test-Path $memory)))
}
exit $failed
