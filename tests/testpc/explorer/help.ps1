if ($env:USERNAME -ne 'WDAGUtilityAccount') { 'BAD  only in the throwaway Windows'; exit 1 }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Threading;
public static class U {
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int t,bool r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern void mouse_event(int f,int x,int y,int d,IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k,byte s,int f,IntPtr e);
  public static void Key(int k,bool down){ keybd_event((byte)k,0,down?0:2,IntPtr.Zero); Thread.Sleep(40); }
  public static void Click(int x,int y){ SetCursorPos(x,y); Thread.Sleep(80); mouse_event(2,0,0,0,IntPtr.Zero); Thread.Sleep(50); mouse_event(4,0,0,0,IntPtr.Zero); Thread.Sleep(150); }
  public static void Drag(int x,int y,int X,int Y,int key,bool right){ SetCursorPos(x,y); Thread.Sleep(150); mouse_event(right?8:2,0,0,0,IntPtr.Zero); Thread.Sleep(200);
    for(int i=1;i<=25;i++){ SetCursorPos(x+(X-x)*i/25,y+(Y-y)*i/25); mouse_event(1,1,0,0,IntPtr.Zero); mouse_event(1,-1,0,0,IntPtr.Zero); Thread.Sleep(25);} 
    if(key!=0) Key(key,true); for(int i=0;i<12;i++){ SetCursorPos(X+i%2,Y); mouse_event(1,1,0,0,IntPtr.Zero); Thread.Sleep(40);} 
    mouse_event(right?16:4,0,0,0,IntPtr.Zero); Thread.Sleep(300); if(key!=0) Key(key,false); }
}
'@
[void][U]::SetProcessDPIAware()
$sh = New-Object -ComObject Shell.Application
function Shut { foreach ($w in @($sh.Windows())) { try { $w.Quit() } catch {} }; Start-Sleep -m 500 }
function Open($p, $x) { $h0 = @($sh.Windows() | % HWND); Start-Process explorer.exe "/n,`"$p`""; for ($i = 0; $i -lt 60; $i++) { Start-Sleep -m 250; $w = $sh.Windows() | ? { $h0 -notcontains $_.HWND } | Select-Object -First 1; if ($w) { break } }
  Start-Sleep -m 1200; $h = [IntPtr]$w.HWND; [void][U]::MoveWindow($h, $x, 20, 640, 560, $true); try { $w.Document.CurrentViewMode = 4 } catch {}; Start-Sleep -m 500; $h }
function Pane($h) { $a = [Windows.Automation.AutomationElement]::FromHandle($h); $c = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ClassNameProperty, 'UIItemsView'); $a.FindFirst('Descendants', $c) }
function Item($h, $name) { $p = Pane $h; $c = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty, $name); $i = $p.FindFirst('Descendants', $c); if (-not $i) { throw "no item $name" }; $r = $i.Current.BoundingRectangle; @([int]($r.X + 30), [int]($r.Y + $r.Height / 2)) }
function Empty_($h) { $r = (Pane $h).Current.BoundingRectangle; @([int]($r.X + $r.Width * .55), [int]($r.Y + $r.Height * .85)) }
function Combo($k) { [U]::Key(0x11, $true); [U]::Key($k, $true); [U]::Key($k, $false); [U]::Key(0x11, $false); Start-Sleep -m 400 }
function Say($t) { "$t"; Add-Content C:\out\probe.txt "`n== $t" }
function Shot($n) { $b = [Windows.Forms.SystemInformation]::VirtualScreen; $i = New-Object Drawing.Bitmap $b.Width, $b.Height; $g = [Drawing.Graphics]::FromImage($i); $g.CopyFromScreen($b.X, $b.Y, 0, 0, $i.Size); $i.Save("C:\out\$n.png"); $g.Dispose(); $i.Dispose() }
function Drive_($l) { "create vdisk file=C:\t\$l.vhdx maximum=600 type=expandable`nselect vdisk file=C:\t\$l.vhdx`nattach vdisk`ncreate partition primary`nformat fs=ntfs quick`nassign letter=$l" | Out-File C:\t\dp.txt -Encoding ascii; diskpart /s C:\t\dp.txt | Out-Null }
