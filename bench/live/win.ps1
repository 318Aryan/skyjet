Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Windows.Forms
Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class Hand { // counts only real mouse movements, not those that a program makes
 delegate IntPtr P(int n,IntPtr w,IntPtr l); [DllImport("user32.dll")] static extern IntPtr SetWindowsHookEx(int i,P p,IntPtr m,uint t); [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr h,int n,IntPtr w,IntPtr l);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern IntPtr GetModuleHandle(string n); static P keep,keys; public static int Last=Environment.TickCount-600000;
 public static void Go(){var t=new System.Threading.Thread(()=>{keep=(n,w,l)=>{if(n>=0&&(Marshal.ReadInt32(l,12)&1)==0)Last=Environment.TickCount;return CallNextHookEx(IntPtr.Zero,n,w,l);};SetWindowsHookEx(14,keep,GetModuleHandle(null),0);keys=(n,w,l)=>{if(n>=0&&(Marshal.ReadInt32(l,8)&16)==0)Last=Environment.TickCount;return CallNextHookEx(IntPtr.Zero,n,w,l);};SetWindowsHookEx(13,keys,GetModuleHandle(null),0);System.Windows.Forms.Application.Run();});t.IsBackground=true;t.Start();}
}
public static class W {
 [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out R r); [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int t,uint f);
 public static int Orb(int x,int y){int n=0;EnumWindows((h,l)=>{if(IsWindowVisible(h)&&T(h)=="Skyjet"&&Pn(h).StartsWith("skyjet")){R r;GetWindowRect(h,out r);SetWindowPos(h,IntPtr.Zero,x-(r.r-r.l)/2,y-(r.b-r.t)/2,0,0,21);n++;}return true;},IntPtr.Zero);return n;}
 public struct Pt{public int x,y;} [DllImport("user32.dll")] static extern bool GetCursorPos(out Pt p); [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Pt p); [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h,uint f);
 public static string Under(){Pt p;GetCursorPos(out p);return Pn(GetAncestor(WindowFromPoint(p),2));}
 [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h,int c); [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder s,int n);
 static string Pn(IntPtr h){try{return System.Diagnostics.Process.GetProcessById((int)P(h)).ProcessName.ToLower();}catch{return"";}}
 static bool Ours(IntPtr h){var n=Pn(h);if(n=="explorer"){var c=new StringBuilder(100);GetClassName(h,c,100);return c.ToString()=="CabinetWClass";}return (",chrome,msedge,applicationframehost,calculatorapp,systemsettings,mspaint,winword,excel,powerpnt,vlc,snippingtool,charmap,code,soundrecorder,discord,telegram,whatsapp,whatsapp.root,taskmgr,msinfo32,").Contains(","+n+",");}
 public static int Tidy(string keep){int n=0;var k=","+keep+",";EnumWindows((h,l)=>{if(IsWindowVisible(h)&&T(h)!=""&&!k.Contains(","+h.ToInt64()+",")&&Ours(h)){PostMessage(h,16,IntPtr.Zero,IntPtr.Zero);n++;}return true;},IntPtr.Zero);return n;}
 public static void Terminal(){EnumWindows((h,l)=>{if(IsWindowVisible(h)&&Pn(h)=="windowsterminal")ShowWindow(h,7);return true;},IntPtr.Zero);}
 public static string All(){var o=new System.Collections.Generic.List<string>();EnumWindows((h,l)=>{if(IsWindowVisible(h)&&T(h)!="")o.Add(h.ToInt64().ToString());return true;},IntPtr.Zero);return string.Join(",",o);}
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 public struct R{public int l,t,r,b;} [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h,int a,out R r,int n);
 delegate bool E(IntPtr h,IntPtr l); [DllImport("user32.dll")] static extern bool EnumWindows(E e,IntPtr l);
 public static string T(IntPtr h){var s=new StringBuilder(500);GetWindowText(h,s,500);return s.ToString();}
 public static uint P(IntPtr h){uint p;GetWindowThreadProcessId(h,out p);return p;}
 public static int[] F(IntPtr h){R r;DwmGetWindowAttribute(h,9,out r,16);return new[]{r.l,r.t,r.r-r.l,r.b-r.t};}
 public static int Count(System.Collections.Generic.HashSet<uint> ids){int n=0;EnumWindows((h,l)=>{if(IsWindowVisible(h)&&ids.Contains(P(h))&&T(h)!="")n++;return true;},IntPtr.Zero);return n;}
}
[Guid("5CDF2C82-841E-4546-9722-0CF74078229A"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IV{int a();int b();int c();int d();int e(float f,Guid g);int f();int G(out float v);int h();int i();int j();int k();int l([MarshalAs(UnmanagedType.Bool)]bool m,Guid g);int M([MarshalAs(UnmanagedType.Bool)]out bool m);}
[Guid("D666063F-1587-4E43-81F1-B948E807363F"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface ID{int A(ref Guid i,int c,IntPtr p,[MarshalAs(UnmanagedType.IUnknown)]out object o);}
[Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IE{int a();int G(int f,int r,out ID d);}
[ComImport,Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class DE{}
public static class V{static IV I(){ID d;((IE)new DE()).G(0,1,out d);var g=typeof(IV).GUID;object o;d.A(ref g,1,IntPtr.Zero,out o);return(IV)o;}
 public static int L(){float v;I().G(out v);return(int)Math.Round(v*100);} public static bool M(){bool m;I().M(out m);return m;}}
'@
[Console]::OutputEncoding=[Text.Encoding]::UTF8;[Hand]::Go()
while($null -ne ($l=[Console]::In.ReadLine())){ if($l -like 'tidy *'){if([Environment]::TickCount-[Hand]::Last -gt 8000){[W]::Terminal()};'{"n":'+[W]::Tidy($l.Substring(5))+'}';continue}; if($l -eq 'orb'){$b=[Windows.Forms.Screen]::PrimaryScreen.Bounds;'{"n":'+[W]::Orb($b.Width/2,$b.Height/2)+'}';continue}; if($l -like 'close *'){[void][W]::PostMessage([IntPtr][long]$l.Substring(6),16,0,0);'{}';continue}
  $h=[W]::GetForegroundWindow();$r=[W]::F($h);$ids=New-Object 'System.Collections.Generic.HashSet[uint32]';Get-Process chrome -EA 0|%{[void]$ids.Add([uint32]$_.Id)}
 $new=(Get-ChildItem "$env:USERPROFILE\Downloads" -File -EA 0|sort LastWriteTime -Desc|select -First 1).Name
 $note='';if([W]::T($h) -match 'skyfall-test'){try{$e=[Windows.Automation.AutomationElement]::FromHandle($h).FindFirst('Descendants',(New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ControlTypeProperty,[Windows.Automation.ControlType]::Document)));$note=$e.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern).DocumentRange.GetText(4000)}catch{}}
 @{note=$note;under=[W]::Under();hands=[Environment]::TickCount-[Hand]::Last;all=[W]::All();fg=@{hwnd="$h";title=[W]::T($h);proc=(Get-Process -Id ([W]::P($h)) -EA 0).Name;x=$r[0];y=$r[1];w=$r[2];h=$r[3]};vol=[V]::L();mute=[V]::M();windows=[W]::Count($ids);newest="$new";free=[math]::Round((Get-PSDrive D).Free/1GB,1)}|ConvertTo-Json -Compress -Depth 4 }
