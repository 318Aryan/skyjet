# The thirty-five long tasks of long.mjs with a given Skyjet, without sound. A touch of the mouse or keyboard ends it; the same command goes on with what has no result yet.
# -Only 16,28 runs just those, by their number in long.mjs, whether they have a result or not.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Out, [string]$Only = 'rest')
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
[Guid("5CDF2C82-841E-4546-9722-0CF74078229A"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IV{int a();int b();int c();int d();int e(float f,Guid g);int f();int G(out float v);int h();int i();int j();int k();int l([MarshalAs(UnmanagedType.Bool)]bool m,ref Guid g);int M([MarshalAs(UnmanagedType.Bool)]out bool m);}
[Guid("D666063F-1587-4E43-81F1-B948E807363F"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface ID{int A(ref Guid i,int c,IntPtr p,[MarshalAs(UnmanagedType.IUnknown)]out object o);}
[Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IE{int a();int G(int f,int r,out ID d);}
[ComImport,Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class DE{}
public static class Snd{static IV I(){ID d;((IE)new DE()).G(0,1,out d);var g=typeof(IV).GUID;object o;d.A(ref g,1,IntPtr.Zero,out o);return(IV)o;}
 public static bool Get(){bool m;I().M(out m);return m;} public static void Set(bool m){var g=Guid.Empty;I().l(m,ref g);}}
'@
if (-not (Test-Path $Exe)) { throw "there is no $Exe" }
$Out = [IO.Path]::GetFullPath($Out); $was = [Snd]::Get(); [Snd]::Set($true)
if (-not [Snd]::Get()) { throw 'The sound could not be switched off, so nothing was run' }
try { & "$PSScriptRoot\run.ps1" -Exe $Exe -Out $Out -Only $Only -Tasks long.mjs } finally { [Snd]::Set($was) }
