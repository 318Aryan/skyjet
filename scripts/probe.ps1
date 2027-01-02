param($msix)
Add-AppxPackage $msix; $pkg = Get-AppxPackage Skyjet.Test; $fam = $pkg.PackageFamilyName
function Inside($cmd, $a) { Invoke-CommandInDesktopPackage -PackageFamilyName $fam -AppId Skyjet -Command $cmd -Args $a -PreventBreakaway }
"== desktop tests"
$exe = (Get-ChildItem target\debug -Recurse -Filter skyfall_win-*.exe | Sort-Object LastWriteTime | Select-Object -Last 1).FullName
foreach ($t in 'old_against_new', 'takeover_is_noticed', 'stop_shortcut_fires', 'calculator_by') {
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
Copy-Item "$($pkg.InstallLocation)\skyjet.exe" "$env:TEMP\skyjet.exe"
foreach ($from in "$env:TEMP\skyjet.exe", "shell:AppsFolder\$fam!Skyjet") {
  Start-Process $from; Start-Sleep 75
  $p = Get-Process skyjet; "running $($p.Id) $($p.Path)"
  $null = [K.A]::CreateRemoteThread($p.Handle, [IntPtr]::Zero, [IntPtr]::Zero, [IntPtr]16, [IntPtr]::Zero, 0, [IntPtr]::Zero)
  $q = $null
  for ($i = 0; $i -lt 30; $i++) { Start-Sleep 2; $q = Get-Process skyjet -ErrorAction SilentlyContinue; if ($q -and $q.Id -ne $p.Id) { break } }
  "after the crash: $($q.Id) $($q.Path)"
  Get-Process skyjet -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 5
}
Get-WinEvent -FilterHashtable @{ LogName = 'Application'; ProviderName = 'Application Error', 'Windows Error Reporting' } -MaxEvents 4 -ErrorAction SilentlyContinue | ForEach-Object { $_.Message.Split("`n")[0..12] -join ' ' }
