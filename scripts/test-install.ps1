# Installs, starts and removes Skyjet as a new user would, with its own empty data folder.
#   -Models also downloads the speech models through the app (about 1 GB).
# A package for the Store (.msix) uses the real folders of this account, so it is only tried on a throw-away machine.
param([Parameter(Mandatory)][string]$Installer, [switch]$Models, [string]$Work = (Join-Path $env:TEMP "skyfall-install-test-$PID"))
$ErrorActionPreference = 'Stop'
$store = $Installer -like '*.msix'
if ($store -and -not $env:GITHUB_ACTIONS) { throw 'A Store package is only tried on GitHub''s machines' }
if (Get-Process skyjet*, skyfall* -ErrorAction SilentlyContinue) { throw 'Skyjet is running. Quit it first' }
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Skyjet'
if (Test-Path $uninstall) { throw 'Skyjet is already installed. This test would remove it' }
# The uninstaller leaves this on purpose: where to install next time.
$memory = 'HKCU:\Software\Skyjet contributors\Skyjet'; $before = (Get-ItemProperty $memory -ErrorAction SilentlyContinue).'(default)'
New-Item -ItemType Directory -Force $Work | Out-Null
$app = Join-Path $Work 'app'; $data = "$Work\data"; $failed = 0
$hosts = 'HKCU:\Software\Google\Chrome\NativeMessagingHosts\app.skyfall.browser'
# What only the normal installer and a Store app that misses its own folder would make.
$elsewhere = "$env:LOCALAPPDATA\app.skyfall.desktop"
function Check($name, $ok, $more = '') { if ($ok) { "PASS $name $more" } else { "FAIL $name $more"; $script:failed++ } }
Add-Type -Namespace Win -Name Api -MemberDefinition '[DllImport("user32", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t); [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr h); [DllImport("user32", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr after, string c, string t); [DllImport("user32", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, System.Text.StringBuilder l); [DllImport("user32")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr x); [DllImport("kernel32", CharSet = CharSet.Unicode)] public static extern int GetPackageFamilyName(IntPtr p, ref uint n, System.Text.StringBuilder s);'
# A page also answers while its window is hidden, so the window itself is looked at.
function Visible($title) { for ($i = 0; $i -lt 50; $i++) { if ([Win.Api]::IsWindowVisible([Win.Api]::FindWindow('Tauri Window', $title))) { return $true }; Start-Sleep -Milliseconds 100 }; $false }
$port = '--remote-debugging-port=9334'
# WebView2 ignores the variable below when it runs as administrator, as on GitHub's machines. It still reads this policy.
$policy = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments'; $newKey = $false
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
$p = $null
try {
  $t = Get-Date
  if ($store) {
    $old = @(Get-AppxPackage).PackageFullName
    Add-AppxPackage $Installer
    $pkg = Get-AppxPackage | Where-Object { $_.PackageFullName -notin $old } | Select-Object -First 1
    $app = $pkg.InstallLocation; $data = "$env:LOCALAPPDATA\Packages\$($pkg.PackageFamilyName)\LocalState"
  } else {
    # NSIS wants /D last and unquoted.
    $i = Start-Process $Installer "/S /D=$app" -Wait -PassThru
  }
  Check 'silent install' (($store -or $i.ExitCode -eq 0) -and (Test-Path "$app\skyjet.exe")) "$([int]((Get-Date) - $t).TotalSeconds) s"
  Check 'licence files are installed' ((Test-Path "$app\LICENSE.txt") -and (Test-Path "$app\THIRD-PARTY-NOTICES.txt"))
  Check 'listed in Windows apps' ($(if ($store) { [bool](Get-StartApps | Where-Object AppID -eq "$($pkg.PackageFamilyName)!Skyjet") } else { Test-Path $uninstall }))
  $env:SKYFALL_DATA_DIR = $data; $env:WEBVIEW2_USER_DATA_FOLDER = "$Work\web"
  # A new user has neither developer tools nor Claude Code on the PATH.
  $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $port
  if ($admin) {
    if (-not (Test-Path $policy)) { New-Item -Force $policy | Out-Null; $newKey = $true }
    Set-ItemProperty $policy 'skyjet.exe' $port
  }
  $t = Get-Date
  # A Store app is started by Windows, as from the Start menu, and gets none of the variables above.
  if ($store) { Start-Process "shell:AppsFolder\$($pkg.PackageFamilyName)!Skyjet"; while (-not $p -and ((Get-Date) - $t).TotalSeconds -lt 30) { Start-Sleep -Milliseconds 300; $p = Get-Process skyjet -ErrorAction SilentlyContinue } } else { $p = Start-Process "$app\skyjet.exe" -PassThru }
  $page = $null
  while (-not $page -and ((Get-Date) - $t).TotalSeconds -lt 60) {
    Start-Sleep -Milliseconds 300
    try { $page = Invoke-RestMethod http://127.0.0.1:9334/json | ForEach-Object { $_ } | Where-Object { $_.url -like '*w=setup*' } | Select-Object -First 1 } catch { }
  }
  Check 'first start opens setup' ($null -ne $page) "$([math]::Round(((Get-Date) - $t).TotalSeconds, 1)) s"
  Check 'the setup window is on the screen' (Visible 'Set up Skyjet')
  if ($page) {
    $none = [Threading.CancellationToken]::None
    function Connect($page) { $script:ws = New-Object Net.WebSockets.ClientWebSocket; $ws.ConnectAsync([uri]$page.webSocketDebuggerUrl, $none).Wait() }
    Connect $page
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
      # The page keeps saying "not downloaded yet" while the voice loads afterwards.
      do { Start-Sleep 2; $s = Call 'setup_status' } while (($s.download.active -or (-not $s.voice.ready -and -not $s.download.error -and (-not $s.voice.error -or $s.voice.error -like '*not downloaded yet*'))) -and ((Get-Date) - $t).TotalMinutes -lt 20)
      Check 'models download and voice starts' $s.voice.ready "$([int]((Get-Date) - $t).TotalSeconds) s $($s.download.error) $($s.voice.error)"
    }
    $null = Js "[...document.querySelectorAll('button')].find(b=>b.textContent==='Skip').click()"
    Check 'the bar opens after setup' (Visible 'Skyjet')
    $left = Invoke-RestMethod http://127.0.0.1:9334/json | ForEach-Object { $_.url }
    Check 'setup is closed' (($left -like '*w=bar*') -and -not ($left -like '*w=setup*')) "$left"
    if ($store) {
      Connect (Invoke-RestMethod http://127.0.0.1:9334/json | ForEach-Object { $_ } | Where-Object { $_.url -like '*w=bar*' })
      # Waits up to 20 s for something to become true.
      function Soon([scriptblock]$test) { for ($i = 0; $i -lt 100; $i++) { if (& $test) { return $true }; Start-Sleep -Milliseconds 200 }; $false }
      function Family($process) { $n = 200; $s = New-Object Text.StringBuilder 200; $null = [Win.Api]::GetPackageFamilyName($process.Handle, [ref]$n, $s); "$s" }
      Check 'runs as the package' ((Family $p) -eq $pkg.PackageFamilyName)
      Check 'keeps its files in the folder of the package' ((Test-Path "$data\skyfall.db") -and (Test-Path "$data\EBWebView") -and -not (Test-Path $elsewhere))

      # As Claude Code and Codex start it. The wrong token shows in the log that the way in is open and guarded.
      $env:SKYFALL_PIPE = (Get-ChildItem \\.\pipe\ | Where-Object Name -match '^skyfall-[0-9a-f]{16}$').FullName; $env:SKYFALL_TOKEN = 'wrong'
      $null = '' | & "$app\skyjet.exe" --mcp
      Check 'a program from outside reaches it through --mcp' (Soon { Select-String "$data\skyfall.log" -Pattern 'rejected a client without the right token' -Quiet }) $env:SKYFALL_PIPE

      $null = Call 'browser_allow' '{on:true}'
      $file = (Get-ItemProperty $hosts -ErrorAction SilentlyContinue).'(default)'
      Check 'browsers see the entry for the extension' ($file -and (Test-Path (Get-Content $file -Raw | ConvertFrom-Json).path)) $file
      $edge = Start-Process "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe" "--headless=new --no-first-run --user-data-dir=$Work\edge --load-extension=$data\browser-extension https://example.com" -PassThru
      Check 'Edge starts it and the extension connects' (Soon { (Call 'browser_status').connected -contains 'msedge' })
      Stop-Process -Name msedge -Force; $null = $edge
      $null = Call 'browser_allow' '{on:false}'
      Check 'the entry can be removed' (-not (Test-Path $hosts))

      foreach ($who in 'claude_code', 'chatgpt') {
        "before: $(Call 'provider_status' "{provider:'$who'}" | ConvertTo-Json -Compress)"
        $null = Call 'connect' "{provider:'$who'}"
        for ($i = 0; $i -lt 150; $i++) { Start-Sleep 2; $c = Call 'connecting'; if ($c.stage -ne 'install') { break } }
        "$who after $($i * 2) s: $($c | ConvertTo-Json -Compress)"; Start-Sleep 8
        "then: $(Call 'connecting' | ConvertTo-Json -Compress) $(Get-Process claude, codex* -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Path) [$(Family $_)]" })"
        "status: $(Call 'provider_status' "{provider:'$who'}" | ConvertTo-Json -Compress)"
        $null = Call 'cancel_connect'; Start-Sleep 4; Get-Process claude, codex*, msedge -ErrorAction SilentlyContinue | Stop-Process -Force
      }
      Get-ChildItem $data | ForEach-Object Name
      function Press($keys) { foreach ($k in $keys) { [Win.Api]::keybd_event($k, 0, 0, [UIntPtr]::Zero) }; foreach ($k in $keys[-1..-$keys.Count]) { [Win.Api]::keybd_event($k, 0, 2, [UIntPtr]::Zero) } }
      function Shown { [Win.Api]::IsWindowVisible([Win.Api]::FindWindow('Tauri Window', 'Skyjet')) }
      Press 0x11, 0x12, 0x20; $gone = Soon { -not (Shown) }
      Press 0x11, 0x12, 0x20
      Check 'Ctrl+Alt+Space hides and shows the bar' ($gone -and (Soon { Shown }))

      $null = Js "await window.__TAURI_INTERNALS__.invoke('submit',{text:'open notepad'})"
      $null = Soon { (Get-Process notepad -ErrorAction SilentlyContinue).MainWindowHandle }
      $note = Get-Process notepad -ErrorAction SilentlyContinue | Select-Object -First 1
      Check 'opens another app, outside of its own package' ($note -and (Family $note) -ne $pkg.PackageFamilyName) "$(if ($note) { Family $note })"
      if ($note) {
        $null = Js "await window.__TAURI_INTERNALS__.invoke('submit',{text:'type hello world'})"
        function Written { foreach ($c in 'Edit', 'RichEditD2DPT') { $s = New-Object Text.StringBuilder 200; $h = [Win.Api]::FindWindowEx($note.MainWindowHandle, [IntPtr]::Zero, $c, [NullString]::Value); if ($h -ne [IntPtr]::Zero) { $null = [Win.Api]::SendMessage($h, 13, 200, $s); "$s" } } }
        Check 'types into the other app' (Soon { (Written) -match 'hello world' }) "$(Written)"
        Stop-Process $note -Force
      }
    }
  }
  Check 'still running' (-not $p.HasExited)
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process $p -Force; Start-Sleep 2 }
  if (Test-Path "$data\skyfall.log") { Get-Content "$data\skyfall.log" -Tail 5 }
  if ($store -and $pkg) {
    Remove-AppxPackage $pkg.PackageFullName
    Check 'uninstall removes the program' (-not (Test-Path "$app\skyjet.exe") -and -not (Get-AppxPackage $pkg.Name))
    Check 'uninstall removes its files, models and all' (-not (Test-Path $data) -and -not (Test-Path $elsewhere) -and -not (Test-Path $hosts))
  }
  if (-not $store -and (Test-Path "$app\uninstall.exe")) {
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
