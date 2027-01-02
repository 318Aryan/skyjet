param($msix)
Add-AppxPackage $msix; $pkg = Get-AppxPackage Skyjet.Test; $exe = "$($pkg.InstallLocation)\skyjet.exe"
icacls $exe; icacls $pkg.InstallLocation; icacls (Split-Path $pkg.InstallLocation)
Set-Content C:\Users\Public\t.cmd "@whoami /groups > C:\Users\Public\who.txt`r`n@`"$exe`" --mcp > C:\Users\Public\out.txt 2>&1`r`n@echo exit %errorlevel% >> C:\Users\Public\out.txt"
runas /trustlevel:0x20000 "cmd /c C:\Users\Public\t.cmd"
Start-Sleep 8
Get-Content C:\Users\Public\who.txt | Select-String 'Administrators|Mandatory'
Get-Content C:\Users\Public\out.txt
