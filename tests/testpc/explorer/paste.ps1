. C:\mine\help.ps1
$UIA = [Windows.Automation.AutomationElement]; $Inst = "$env:LOCALAPPDATA\Programs\Hikyaku"; $OwnKey = 'HKCU:\Software\Hikyaku\Explorer'; $dll = "$Inst\Hikyaku-Explorer.dll"
$ids = '{3F0C7A11-5D2E-4C8B-9A36-71E40BD528C1}', '{3F0C7A12-5D2E-4C8B-9A36-71E40BD528C1}'
$ja = ([IO.File]::ReadAllText('C:\mine\ja.json') | ConvertFrom-Json)
function L($k) { $j = $ja.PSObject.Properties[$k].Value; $k = ($k -split '\|\|')[0]; if (-not $j) { "     no text $k" | Out-Host }; '^\W*(' + [regex]::Escape($k) + '|' + [regex]::Escape($j) + ')' -replace '\\\{version}', '.*' }
$bad = 0; function Check($t, $ok) { if ($ok) { "OK   $t" } else { "BAD  $t"; $script:bad++; Shot ("bad" + ($t -replace '\W', '').Substring(0, [Math]::Min(24, ($t -replace '\W', '').Length))) } }
function Until($s, [scriptblock]$is) { $w = [Diagnostics.Stopwatch]::StartNew(); while ($w.Elapsed.TotalSeconds -lt $s) { $r = & $is; if ($r) { return $r }; Start-Sleep -m 150 } }
function Wins { $c = New-Object Windows.Automation.PropertyCondition ($UIA::ProcessIdProperty, 0); foreach ($p in Get-Process | ? { $_.Name -like 'Hikyaku*' -and $_.MainWindowHandle -ne 0 }) { try { $UIA::FromHandle($p.MainWindowHandle) } catch {} } }
function Thing($rx) { foreach ($w in Wins) { foreach ($i in $w.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition)) { if ($i.Current.Name -match $rx -and $i.Current.ControlType.ProgrammaticName -match 'Button|CheckBox|ComboBox|TabItem|ListItem') { return $i } } } }
function Do_($rx) { $b = Until 15 { $t = Thing $rx; if ($t -and $t.Current.IsEnabled) { $t } }; if (-not $b) { "     nothing called $rx"; Shot nothing; return }; $q = $null
  if ($b.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$q)) { $q.Invoke() } elseif ($b.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$q)) { $q.Toggle() } else { $b.SetFocus() }; Start-Sleep -m 500 }
function Said { (Wins | % { $_.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition) | ? { $_.Current.ControlType.ProgrammaticName -match 'Text' } | % { $_.Current.Name } }) -join ' | ' }
function Bye { Get-Process Hikyaku* -EA 0 | % { [void]$_.CloseMainWindow() }; if (-not (Until 8 { -not (Get-Process Hikyaku* -EA 0) })) { '     Hikyaku did not close by itself'; Shot open; Get-Process Hikyaku* | Stop-Process -Force } }
# UAC is off in here, and then the classes of one person are ignored. The same keys, for everybody of this throwaway Windows.
$at = 'Directory\shellex\DragDropHandlers', 'Drive\shellex\DragDropHandlers', '*\shellex\ContextMenuHandlers', 'Directory\shellex\ContextMenuHandlers', 'Directory\Background\shellex\ContextMenuHandlers'
function Mirror { $u = [Microsoft.Win32.Registry]::CurrentUser; $m = [Microsoft.Win32.Registry]::LocalMachine
  foreach ($p in ($ids | % { "Software\Classes\CLSID\$_\InprocServer32" }) + ($at | % { "Software\Classes\$_\Hikyaku" })) { $s = $u.OpenSubKey($p); if ($s) { $d = $m.CreateSubKey($p); foreach ($n in $s.GetValueNames()) { $d.SetValue($n, $s.GetValue($n)) }; $d.Close(); $s.Close() } else { $m.DeleteSubKeyTree($p, $false) } } }
function Traces { @(reg query HKCU\Software /f Hikyaku /s 2>$null | ? { $_ -match '^HKEY|REG_' }) + @(reg query HKCU\Software /f 3F0C7A1 /s 2>$null | ? { $_ -match '^HKEY|REG_' }) | ? { $_ -notmatch 'UFH|Hikyaku\.lnk|FriendlyAppName|MuiCache|FeatureUsage|UserAssist|RecentDocs|TypedPaths|ComDlg32|RunMRU|AppCompat|SessionInfo|Compatibility Assistant|StartPage|\\Search' } }
$v = (Get-Process explorer).Id
md C:\t, C:\x -Force | Out-Null; Copy-Item C:\mine\Hikyaku-Windows.exe C:\x\Hikyaku-Setup-1.0.1.exe
$go = (L 'Install') + '|' + (L 'Update to {version}')
function Setup_($tick) { Start-Process C:\x\Hikyaku-Setup-1.0.1.exe; [void](Until 20 { Thing $go }); Start-Sleep 2; if ($tick) { $n = L 'Use Hikyaku in Explorer: ask when I paste files, and add it to the right-click menu'; Do_ $n; $q = $null; [void](Thing $n).TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$q); "     the box: $($q.Current.ToggleState)" }; Shot "setup$tick"; Do_ $go; [void](Until 20 { Thing (L 'Open Hikyaku') }); Shot "setupdone$tick"; Bye }


Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.ComponentModel; using System.Runtime.InteropServices; using System.Text;
public static class T {
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(int a,bool i,int p);
  [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
  [DllImport("advapi32.dll",SetLastError=true)] static extern bool OpenProcessToken(IntPtr h,int a,out IntPtr t);
  [DllImport("advapi32.dll",SetLastError=true)] static extern bool GetTokenInformation(IntPtr t,int c,IntPtr b,int n,out int r);
  [DllImport("advapi32.dll",SetLastError=true)] static extern bool SetTokenInformation(IntPtr t,int c,ref Label l,int n);
  [DllImport("advapi32.dll",SetLastError=true)] static extern bool DuplicateTokenEx(IntPtr t,int a,IntPtr s,int l,int k,out IntPtr n);
  [DllImport("advapi32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern bool ConvertStringSidToSid(string s,out IntPtr p);
  [DllImport("advapi32.dll",SetLastError=true)] static extern bool CreateRestrictedToken(IntPtr t,int f,int a,IntPtr b,int c,IntPtr d,int e,IntPtr g,out IntPtr n);
  [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthority(IntPtr s,int i);
  [DllImport("advapi32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern bool CreateProcessWithTokenW(IntPtr t,int f,string app,StringBuilder cmd,int c,IntPtr e,string d,ref Start s,out Info i);
  [StructLayout(LayoutKind.Sequential)] struct Label { public IntPtr sid; public int attr; }
  [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] struct Start { public int cb; public string r,desk,title; public int x,y,w,h,cx,cy,fill,flags; public short show,n; public IntPtr r2,i,o,e; }
  [StructLayout(LayoutKind.Sequential)] struct Info { public IntPtr p,t; public int pid,tid; }
  public delegate bool Each(IntPtr h,IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e,IntPtr l);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder b,int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h,int m,IntPtr w,IntPtr l);
  [DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr h,out int p);
  public static IntPtr[] Folders(){ var l=new List<IntPtr>(); EnumWindows((h,x)=>{ var b=new StringBuilder(64); GetClassName(h,b,64); if(b.ToString()=="CabinetWClass"&&IsWindowVisible(h)) l.Add(h); return true; },IntPtr.Zero); return l.ToArray(); }
  public static int Owner(IntPtr h){ int p; GetWindowThreadProcessId(h,out p); return p; }
  public static int Level(int pid){ IntPtr t; int r; if(!OpenProcessToken(OpenProcess(0x1000,false,pid),8,out t)) return -1; IntPtr b=Marshal.AllocHGlobal(256); if(!GetTokenInformation(t,25,b,256,out r)) return -2; return Marshal.ReadInt32(GetSidSubAuthority(Marshal.ReadIntPtr(b),0)); }
  // This program's own rights, lowered to the ordinary level.
  public static int Ordinary(string cmd){ IntPtr t,n; if(!OpenProcessToken(GetCurrentProcess(),0xF01FF,out t)) throw new Win32Exception(); if(!CreateRestrictedToken(t,4,0,IntPtr.Zero,0,IntPtr.Zero,0,IntPtr.Zero,out n)) throw new Win32Exception();
    var l=new Label(); l.attr=0x20; if(!ConvertStringSidToSid("S-1-16-8192",out l.sid)) throw new Win32Exception(); if(!SetTokenInformation(n,25,ref l,Marshal.SizeOf(l)+12)) throw new Win32Exception();
    var s=new Start(); s.cb=Marshal.SizeOf(s); s.desk="winsta0\\default"; Info i; if(!CreateProcessWithTokenW(n,1,null,new StringBuilder(cmd),0,IntPtr.Zero,null,ref s,out i)) throw new Win32Exception(); return i.pid; }
}
'@

"     UAC: $((Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System).EnableLUA)   this script: level $([T]::Level($PID))"
Get-Process explorer -EA 0 | % { "     Explorer $($_.Id): level $([T]::Level($_.Id)) (8192 ordinary, 12288 administrator)" }
$sh = New-Object -ComObject Shell.Application
$bin = New-Object -ComObject Shell.Application
function Fresh { Shut; Bye; foreach ($p in 'C:\t\src', 'C:\t\same', 'Y:\dst') { if (Test-Path $p) { Get-ChildItem $p -Recurse -File | % { [IO.File]::Delete($_.FullName) }; [IO.Directory]::Delete($p, $true) }; md $p | Out-Null }; md C:\t\src\sub | Out-Null; 'a', 'b' | % { Set-Content "C:\t\src\$_.txt" "text $_" } }
function Has($p) { (Get-ChildItem $p -Recurse -File -EA 0 | % { "$($_.Name)=$((Get-Content $_.FullName -First 1 -EA 0))" } | Sort-Object) -join ' ' }
function Key_($k) { [U]::Key($k, $true); [U]::Key($k, $false); Start-Sleep -m 600 }
function Question { $c = New-Object Windows.Automation.PropertyCondition ($UIA::ClassNameProperty, '#32770'); foreach ($w in $UIA::RootElement.FindAll('Children', $c)) { if ($w.Current.Name -eq 'Hikyaku') { return $w } }; foreach ($x in $UIA::RootElement.FindAll('Children', (New-Object Windows.Automation.PropertyCondition ($UIA::ClassNameProperty, 'CabinetWClass')))) { $w = $x.FindFirst('Children', $c); if ($w -and $w.Current.Name -eq 'Hikyaku') { return $w } } }
function Case($name, $to, $what) { "--- $name"; try { Fresh; $a = Open C:\t\src 0; $b = Open $to 645; & $what $a $b } catch { Check "$name : $_" $false }; Key_ 0x1B }
function Paste_($a, $b, $k, $item = 'a.txt') { $p = Item $a $item; [U]::Click($p[0], $p[1]); Combo $k; $p = Empty_ $b; [U]::Click($p[0], $p[1]); Combo 0x56 }
function Asked { [bool](Until 5 { Question }) }
function NotAsked { -not (Until 2.5 { Question }) }


function Shut { [T]::Folders() | % { [void][T]::PostMessage($_, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }; Start-Sleep 1 }
$levels = @()
function Open($p, $x) { $h0 = [T]::Folders(); Start-Process explorer.exe "/n,`"$p`""; $h = Until 15 { [T]::Folders() | ? { $h0 -notcontains $_ } | Select-Object -First 1 }; if (-not $h) { throw "no window for $p" }
  Start-Sleep -m 1500; [void][U]::MoveWindow($h, $x, 20, 640, 560, $true); Start-Sleep -m 700; $script:levels += [T]::Level([T]::Owner($h)); $h }
"     drive Y: $(Test-Path Y:\)   Windows $((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuild)"
# Cut on drive Y, pasted on C with "always Hikyaku", as a person does it: into ordinary folders and into Windows' own ones.
$log = "$env:LOCALAPPDATA\Hikyaku\Explorer.log"; $home_ = $env:USERPROFILE
function Lines { if (Test-Path $log) { @(Get-Content $log -Encoding utf8) } else { @() } }
function Paste10($name, $to, $k, $expect) {
  "--- $name -> $to"
  try {
    Shut; Bye; $n = "$($name -replace '\W', '').txt"; if (-not (Test-Path Y:\src)) { md Y:\src | Out-Null }; if (-not (Test-Path $to)) { md $to | Out-Null }; [IO.File]::Delete((Join-Path $to $n)); Set-Content "Y:\src\$n" 'text'
    $was = (Lines).Count; $a = Open Y:\src 0; $b = Open $to 645; $p = Item $a $n; [U]::Click($p[0], $p[1]); Combo $k; $e = Empty_ $b; [U]::Click($e[0], $e[1]); Combo 0x56
    $there = [bool](Until 12 { Test-Path (Join-Path $to $n) }); $gone = $k -ne 0x58 -or (Until 5 { -not (Test-Path "Y:\src\$n") }); $by = [bool](Get-Process Hikyaku -EA 0)
    Check "$name : arrived $there, gone from the source $([bool]$gone), Hikyaku runs $by" ($there -and $gone -and ($by -eq $expect))
    Lines | Select-Object -Skip $was | % { "       $_" }
  } catch { Check "$name : $_" $false }; Key_ 0x1B }
function Round_ {
  Set-ItemProperty $OwnKey Way hikyaku; "     way: $((Get-ItemProperty $OwnKey).Way)"
  Paste10 'cut, folder' C:\t\dst 0x58 $true
  Paste10 'cut, Downloads' "$home_\Downloads" 0x58 $true
  Paste10 'cut, Documents' "$home_\Documents" 0x58 $true
  Paste10 'copy, folder' C:\t\dst 0x43 $true
  Paste10 'cut, own folder' "$home_\Made up" 0x58 $true }
# A folder that is a link among ordinary files (2026-12-25: 19 files stayed where they were because of one). Hikyaku moves the rest and names the link.
function Among($name, $way, $files) {
  "--- $name"
  try {
    Shut; Bye; Set-ItemProperty $OwnKey Way $way; $s = "Y:\$($name -replace '\W', '')"; $to = "C:\t\$($name -replace '\W', '')"; md $s, $to, C:\t\elsewhere -Force | Out-Null; Set-Content C:\t\elsewhere\kept.txt kept
    for ($i = 1; $i -le $files; $i++) { Set-Content "$s\f$i.txt" "text $i" }; cmd /c mklink /J "$s\a link" C:\t\elsewhere | Out-Null
    $was = (Lines).Count; $a = Open $s 0; $b = Open $to 645; $p = Item $a 'a link'; [U]::Click($p[0], $p[1]); Combo 0x41; Combo 0x58; $e = Empty_ $b; [U]::Click($e[0], $e[1]); Combo 0x56
    [void](Until 12 { @(Get-ChildItem $to -Filter f*.txt).Count -eq $files }); Start-Sleep 2; Shot ($name -replace '\W', '')
    $r = "arrived $(@(Get-ChildItem $to -Filter f*.txt).Count) of $files, left $(@(Get-ChildItem $s -Filter f*.txt).Count), the link still there $(Test-Path "$s\a link"), at the target $(Test-Path "$to\a link"), what it leads to is whole $((Get-Content C:\t\elsewhere\kept.txt -EA 0) -eq 'kept'), Hikyaku runs $([bool](Get-Process Hikyaku -EA 0))"
    Lines | Select-Object -Skip $was | % { "       $_" }
    $r } catch { "BAD  $name : $_" }; Key_ 0x1B }
function Links {
  $r = @(Among 'a link among three' hikyaku 3); $r; Check 'a link among three: Hikyaku moves the three, the link and what it leads to stay' ("$r" -match 'arrived 3 of 3, left 0, the link still there True, at the target False, what it leads to is whole True, Hikyaku runs True')
  $r = @(Among 'only a link' hikyaku 0); $r; Check 'only a link: Hikyaku says so, Windows would empty the place it leads to' ("$r" -match 'still there True, at the target False, what it leads to is whole True, Hikyaku runs True')
  'for comparison, Windows alone:'; Among 'Windows with a link' windows 3 }
Setup_ $true
Round_
Links
'--- everything it wrote'; Lines
Check 'no name in what it wrote' (-not ((Lines) -match 'cut|txt|Downloads|Documents|WDAG|:\\'))
Shut; Bye; $p = Start-Process "$Inst\Hikyaku.exe" '--uninstall --silent' -PassThru -Wait; Start-Sleep 2; Check 'its log went with it' (-not (Test-Path $log))
"$bad bad"
