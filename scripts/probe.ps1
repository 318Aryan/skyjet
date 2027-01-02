param($msix)
Add-AppxPackage $msix; $pkg = Get-AppxPackage Skyjet.Test; $fam = $pkg.PackageFamilyName
function Inside($cmd, $a) { Invoke-CommandInDesktopPackage -PackageFamilyName $fam -AppId Skyjet -Command $cmd -Args $a -PreventBreakaway }
"== credentials"
Inside cmd.exe "/c cmdkey /generic:SkyjetProbe /user:a /pass:b & echo x> %LOCALAPPDATA%\probe.txt & reg add HKCU\Software\SkyjetProbe /f"
Start-Sleep 5
"credential outside: $(cmdkey /list | Select-String SkyjetProbe)"
"file outside: $(Test-Path $env:LOCALAPPDATA\probe.txt), registry outside: $(Test-Path HKCU:\Software\SkyjetProbe)"
"== desktop tests"
$exe = (Get-ChildItem target\debug\deps\skyfall_win-*.exe | Sort-Object LastWriteTime | Select-Object -Last 1).FullName
foreach ($t in 'old_against_new', 'takeover_is_noticed', 'stop_shortcut_fires', 'an_unseen_window') {
  foreach ($where in 'outside', 'inside') {
    $log = "$env:USERPROFILE\$t-$where.txt"
    $c = "/c `"`"$exe`" --include-ignored --nocapture --test-threads=1 $t > `"$log`" 2>&1 & echo done>> `"$log`"`""
    if ($where -eq 'inside') { Inside cmd.exe $c } else { Start-Process cmd.exe $c }
    for ($i = 0; $i -lt 90; $i++) { Start-Sleep 1; if ((Get-Content $log -Tail 1 -ErrorAction SilentlyContinue) -eq 'done') { break } }
    "---- $t $where"; Get-Content $log | Select-Object -Last 45
  }
}
"== crash and restart"
Add-Type -Namespace K -Name A -MemberDefinition '[DllImport("kernel32")] public static extern IntPtr CreateRemoteThread(IntPtr p, IntPtr a, IntPtr s, IntPtr f, IntPtr x, uint c, IntPtr id);'
Start-Process "shell:AppsFolder\$fam!Skyjet"; Start-Sleep 75
$p = Get-Process skyjet; "running $($p.Id)"
$null = [K.A]::CreateRemoteThread($p.Handle, 0, 0, [IntPtr]16, 0, 0, 0)
for ($i = 0; $i -lt 30; $i++) { Start-Sleep 2; $q = Get-Process skyjet -ErrorAction SilentlyContinue; if ($q -and $q.Id -ne $p.Id) { break } }
"after the crash: $($q.Id) $($q.Path)"
Get-Process skyjet -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
Remove-AppxPackage $pkg.PackageFullName; Start-Sleep 2
"credential after uninstall: $(cmdkey /list | Select-String SkyjetProbe)"
