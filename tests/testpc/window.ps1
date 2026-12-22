# Uses the installed Hikyaku through its own window, with made-up files, and takes pictures.
param([string]$Exe = "$env:LOCALAPPDATA\Programs\Hikyaku\Hikyaku.exe")
. C:\in\lib.ps1
$A = [Windows.Automation.AutomationElement]; $T = [Windows.Automation.ControlType]
function Until($s, [scriptblock]$is) { $w = [Diagnostics.Stopwatch]::StartNew(); while ($w.Elapsed.TotalSeconds -lt $s) { $r = & $is; if ($r) { return $r }; Start-Sleep -m 100 } }
function Things($type) { foreach ($w in [W]::All()) { $f = $w -split '\|', 4; if ((Get-Process -Id $f[1] -EA 0).Name -match '^Hikyaku') { try { $A::FromHandle([IntPtr][int64]$f[0]).FindAll('Descendants', (New-Object Windows.Automation.PropertyCondition($A::ControlTypeProperty, $type))) } catch {} } } }
function Press($rx) { $b = Until 12 { Things $T::Button | ? { $_.Current.Name -match $rx -and $_.Current.IsEnabled } | select -First 1 }; if ($b) { $b.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); "pressed $($b.Current.Name)" } else { "BAD  no button $rx; there are: $((Things $T::Button | % { $_.Current.Name }) -join ', ')" } }
function Text { (Things $T::Text | % { $_.Current.Name }) -join ' | ' }
Get-Process OneDrive -EA 0 | Stop-Process -Force
New-Item -ItemType Directory -Force C:\ui\holiday, C:\ui\to | Out-Null
$r = New-Object Random 3; 1..200 | % { $b = New-Object byte[] $r.Next(3MB); $r.NextBytes($b); [IO.File]::WriteAllBytes("C:\ui\holiday\photo $_.bin", $b) }
$before = Get-ChildItem C:\ui\holiday | % { (Get-FileHash $_.FullName).Hash } | Sort-Object
$p = Start-Process $Exe 'C:\ui\holiday' -PassThru; $null = $p.Handle
[void](Until 20 { Things $T::Button | ? { $_.Current.Name -match 'Move' } }); Shot win-1
Press '^\W*Browse|^\W*Choose'
[void](Until 8 { [W]::All() | ? { $_ -match '\|(Select|Choose|Pick|Browse)' } }); Start-Sleep 1; Shot win-2
Keys 'C:\ui\to'; Start-Sleep -m 400; Keys '{ENTER}'; Start-Sleep 2; Shot win-3
Press '^\W*(Start|Copy files|Copy and verify|Copy \d+|Start copy)'
[void](Until 60 { (Get-ChildItem C:\ui\to -Recurse -File -EA 0 | ? Name -notlike '*partial').Count -eq 200 }); Start-Sleep 2; Shot win-4
$after = Get-ChildItem C:\ui\to -Recurse -File | % { (Get-FileHash $_.FullName).Hash } | Sort-Object
if (-not (Compare-Object $before $after)) { "OK   200 files copied through the window are the same" } else { "BAD  the copies differ: $($after.Count)" }
Text
$p.CloseMainWindow() | Out-Null; if ($p.WaitForExit(8000)) { "OK   it closes, code $($p.ExitCode)" } else { 'BAD  it did not close' }
