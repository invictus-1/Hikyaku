# Uses the installed Hikyaku through its own window, with made-up files, and takes pictures.
param([string]$Exe = "$env:LOCALAPPDATA\Programs\Hikyaku\Hikyaku.exe")
. C:\in\lib.ps1
$A = [Windows.Automation.AutomationElement]; $T = [Windows.Automation.ControlType]
function Until($s, [scriptblock]$is) { $w = [Diagnostics.Stopwatch]::StartNew(); while ($w.Elapsed.TotalSeconds -lt $s) { $r = & $is; if ($r) { return $r }; Start-Sleep -m 100 } }
function Things($type) { foreach ($w in [W]::All()) { $f = $w -split '\|', 4; if ((Get-Process -Id $f[1] -EA 0).Name -match '^Hikyaku') { try { $A::FromHandle([IntPtr][int64]$f[0]).FindAll('Descendants', (New-Object Windows.Automation.PropertyCondition($A::ControlTypeProperty, $type))) } catch {} } } }
function Press($rx) { $b = Until 12 { @($T::Button, $T::TabItem) | % { Things $_ } | ? { $_.Current.Name -match $rx -and $_.Current.IsEnabled } | select -First 1 }; if ($b) { $q = $null; if ($b.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$q)) { $q.Invoke() } elseif ($b.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$q)) { $q.Toggle() } elseif ($b.TryGetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern, [ref]$q)) { $q.Select() }; "pressed $($b.Current.Name)" } else { "BAD  no button $rx; there are: $((Things $T::Button | % { $_.Current.Name }) -join ', ')" } }
function Text { (Things $T::Text | % { $_.Current.Name }) -join ' | ' }
$ui = "C:\ui$(Get-Random -Max 9999)"
Get-Process OneDrive -EA 0 | Stop-Process -Force
New-Item -ItemType Directory -Force "$ui\holiday", "$ui\to" | Out-Null
$r = New-Object Random 3; 1..200 | % { $b = New-Object byte[] $r.Next(3MB); $r.NextBytes($b); [IO.File]::WriteAllBytes("$ui\holiday\photo $_.bin", $b) }
$before = Get-ChildItem $ui\holiday | % { (Get-FileHash $_.FullName).Hash } | Sort-Object
$p = Start-Process $Exe "$ui\holiday" -PassThru; $null = $p.Handle
[void](Until 20 { Things $T::Button | ? { $_.Current.Name -match 'Move' } }); Shot win-1
function Choose($path) {
  Press '^\W*Browse'
  $d = Until 8 { [W]::All() | ? { $_ -match '\|Select Folder$' } | select -First 1 }
  if (-not $d) { 'BAD  no chooser'; return }
  Start-Sleep -m 900; Shot win-2
  $q = $d -split '\|', 4; "chooser at $($q[2]), in front: $([Dlg]::GetForegroundWindow().ToInt64() -eq [int64]$q[0])"
  Keys $path; Start-Sleep -m 500; for ($i = 0; $i -lt 4 -and ([W]::All() | ? { $_ -match '\|Select Folder$' }); $i++) { Keys '{ENTER}'; Start-Sleep -m 900 }
}
Add-Type 'using System; using System.Runtime.InteropServices; public static class Dlg { [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); }'
Choose "$ui\to"; Shot win-3
Press '^\W*Start copy'
[void](Until 60 { @(Get-ChildItem $ui\to -Recurse -File -EA 0 | ? Name -notlike '*partial').Count -eq 200 }); Start-Sleep 2; Shot win-4
$after = Get-ChildItem $ui\to -Recurse -File | % { (Get-FileHash $_.FullName).Hash } | Sort-Object
if (-not (Compare-Object $before @($after | ? { $_ }))) { "OK   200 files copied through the window are the same" } else { "BAD  the copies differ: $($after.Count)" }
Text
# The same files once more, as a move to another drive. The originals belong in the Recycle Bin.
"create vdisk file=$($ui).vhdx maximum=2000 type=expandable`nselect vdisk file=$($ui).vhdx`nattach vdisk`ncreate partition primary`nformat fs=ntfs quick`nassign letter=V" | Out-File "$ui.txt" -Encoding ascii; diskpart /s "$ui.txt" | Out-Null
[void]$p.CloseMainWindow(); if ($p.WaitForExit(8000)) { "OK   it closes, code $($p.ExitCode)" } else { 'BAD  it did not close' }
$p = Start-Process $Exe "$ui\holiday" -PassThru; $null = $p.Handle
Press '^\W*Move$'; Choose 'V:\'; Shot win-5; Press '^\W*Start move'; Start-Sleep 1; Shot win-6; $q = Things $T::Button | ? { $_.Current.IsEnabled } | % { $_.Current.Name }; "buttons: $($q -join ', ')"
if ($q -match '^\W*Move files|^\W*Yes|^\W*Continue') { Press '^\W*Move files|^\W*Yes|^\W*Continue' }
[void](Until 40 { -not (Test-Path $ui\holiday) }); Start-Sleep 1; Shot win-7
$after = Get-ChildItem V:\ -Recurse -File -EA 0 | % { (Get-FileHash $_.FullName).Hash } | Sort-Object
if (-not (Compare-Object $before @($after | ? { $_ })) -and -not (Test-Path $ui\holiday)) { 'OK   200 files moved through the window are the same, the originals are gone' } else { "BAD  move: $(@($after).Count) there, originals still here: $(Test-Path $ui\holiday)" }
$bin = (New-Object -ComObject Shell.Application).Namespace(10).Items() | % Name; if ($bin -match 'holiday|photo') { "OK   the originals are in the Recycle Bin ($(@($bin).Count) things)" } else { "BAD  not in the Recycle Bin: $bin" }
[void]$p.CloseMainWindow(); if (-not $p.WaitForExit(8000)) { 'BAD  it did not close' }
