# One part of Hikyaku's hardest checks, inside a throwaway Windows PC. Never on a PC with files of value.
#   & C:\mine\inside.ps1 <engine|drives|full|pull|share|crash1|crash2|crash3> [rounds]
# box.ps1 runs several at the same time, each with a folder (-At) and drive letters of its own (-Letters: NTFS, exFAT, FAT32), and
# drives, full and pull even by the kind of drive (-Only).
param([string]$Part, [int]$Rounds = 12, [string]$Tools = 'C:\mine', [string]$At = 'C:\t', [string]$Letters = 'VXF', [string]$Only = 'ntfs exfat fat32')
$ErrorActionPreference = 'Continue'; $me = $Tools; $clock = [Diagnostics.Stopwatch]::StartNew(); $V, $X, $F = [string[]][char[]]$Letters
New-Item -ItemType Directory -Force $At | Out-Null
$kinds = @(@($V, 'ntfs'), @($X, 'exfat'), @($F, 'fat32') | ? { $Only -match $_[1] })
function Say($ok, $what, $more = '') { '{0,-4} {1}  {2}  ({3} s)' -f $(if ($ok) { 'OK' } else { 'BAD' }), $what, $more, [math]::Round($clock.Elapsed.TotalSeconds, 1); $clock.Restart() }
# A drive of its own: a disk image with one volume.
function Drive($letter, $fs, $mb = 1500) {
  "create vdisk file=$At\$letter.vhdx maximum=$mb type=expandable`nselect vdisk file=$At\$letter.vhdx`nattach vdisk`ncreate partition primary`nformat fs=$fs quick`nassign letter=$letter" | Out-File $At\dp.txt -Encoding ascii
  $o = diskpart /s $At\dp.txt | Out-String
  if (-not (Test-Path "${letter}:\")) { "BAD  no $fs drive: $o" }
}
function Torture($what, $from, $to, $rounds, $how, $end = 'delete') {
  $o = cmd /c "$me\torture.exe $what $from $to $rounds $how $end 2>&1" | Out-String
  Say ($LASTEXITCODE -eq 0) "$what $from > $to, $how, $end" $o.Trim()
}
function Tree($root, $seed, $big) {
  $r = New-Object Random $seed; $list = @{}; $sha = [Security.Cryptography.SHA256]::Create()
  for ($i = 0; $i -lt 300; $i++) {
    $b = New-Object byte[] $(if ($i -lt $big) { 60MB + $r.Next(9MB) } else { $r.Next(200KB) }); $r.NextBytes($b)
    $d = "$root\d$($i % 9)"; [void][IO.Directory]::CreateDirectory($d); [IO.File]::WriteAllBytes("$d\f$i.bin", $b)
    $list["d$($i % 9)\f$i.bin"] = [BitConverter]::ToString($sha.ComputeHash($b))
  }; $list
}
function Whole($root, $list) { $sha = [Security.Cryptography.SHA256]::Create(); $good = 0; foreach ($k in $list.Keys) { $p = "$root\$k"; if ((Test-Path $p) -and [BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($p))) -eq $list[$k]) { $good++ } }; $good }
# Stops Windows on the spot, as a power cut would: nothing gets written any more.
function Stop-Dead {
  Set-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Control\CrashControl CrashDumpEnabled 0; Set-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Control\CrashControl AutoReboot 1
  Add-Type 'using System; using System.Runtime.InteropServices; public static class Dead { [DllImport("ntdll.dll")] public static extern int RtlAdjustPrivilege(int p, bool on, bool thread, out bool was); [DllImport("ntdll.dll")] public static extern int NtRaiseHardError(uint e, int n, int m, IntPtr p, int o, out int r); }'
}
# The agent runs its command again after the restart: then this only says what was found before.
function Been-Here($n) { if (Test-Path C:\t\been-$n.txt) { Start-Sleep 3; Get-Content C:\t\been-$n.txt; $true } }
function Dead-Now { $w = $false; $r = 0; [void][Dead]::RtlAdjustPrivilege(19, $true, $false, [ref]$w); [void][Dead]::NtRaiseHardError(3221226528, 0, 0, [IntPtr]::Zero, 6, [ref]$r) }

switch ($Part) {
  'engine' {
    Drive $V ntfs
    $env:HIKYAKU_TESTS = "$At\base"; $env:HIKYAKU_OTHER = "${V}:\"; New-Item -ItemType Directory -Force $At\base | Out-Null
    # The lists of words are held against the source, which isn't in here. They run on the building PC.
    Push-Location $At; $o = & "$me\lib.exe" --include-ignored --skip paths::tests --skip words_list:: --skip from_a_cloud_and_into_it 2>&1 | Out-String; $code = $LASTEXITCODE; Pop-Location
    Say ($code -eq 0) 'the engine''s own tests, moves and replacements included' (($o -split "`n" | Select-String 'test result|FAILED|panicked') -join ' / ')
    Torture replace $At\a ${V}:\b $Rounds kill
    Torture replace $At\a $At\b $Rounds kill
  }
  'drives' {
    foreach ($d in $kinds) { Drive $d[0] $d[1] }
    if ($Only -match 'ntfs') {
      Torture move $At\a ${V}:\b $Rounds kill bin
      Torture move $At\a ${V}:\b $Rounds kill
      Torture move $At\a $At\b $Rounds kill
    }
    foreach ($d in $kinds | ? { $_[1] -ne 'ntfs' } | % { $_[0] }) { Torture move $At\a "${d}:\b" ([int]($Rounds / 2)) kill; Torture replace $At\a "${d}:\b" ([int]($Rounds / 3)) kill; Torture move "${d}:\a" $At\b ([int]($Rounds / 3)) kill }
    if ($Only -match 'ntfs') { $bin = @((New-Object -ComObject Shell.Application).Namespace(10).Items()).Count; Say ($bin -gt 0) 'originals are in the Recycle Bin' "$bin things there" }
  }
  'full' {
    foreach ($d in $kinds) { Drive $d[0] $d[1] }
    foreach ($d in $kinds | % { $_[0] }) { Torture move $At\a "${d}:\b" ([int]($Rounds / 3)) full; Torture replace $At\a "${d}:\b" ([int]($Rounds / 3)) full }
  }
  'pull' {
    $kinds = @($kinds | ? { $_[1] -ne 'fat32' }); foreach ($d in $kinds) { Drive $d[0] $d[1] }
    foreach ($d in $kinds | % { $_[0] }) { Torture move $At\a "${d}:\b" $Rounds "pull=$At\$d.vhdx"; Torture replace $At\a "${d}:\b" ([int]($Rounds / 2)) "pull=$At\$d.vhdx" }
  }
  'share' {
    New-Item -ItemType Directory -Force $At\share | Out-Null; New-SmbShare hk $At\share -FullAccess Everyone | Out-Null
    $s = "\\$(if (Get-NetAdapter -Physical -ErrorAction Ignore | ? Status -eq Up) { $env:COMPUTERNAME } else { '127.0.0.1' })\hk"   # a PC without a network knows itself by number only
    for ($i = 0; $i -lt 100 -and -not (Test-Path $s); $i++) { Start-Sleep -m 200 }
    Torture move $At\a "$s\b" $Rounds kill; Torture replace $At\a "$s\b" ([int]($Rounds / 2)) kill
    $list = Tree $At\share\from 5 1
    $j = & "$me\trial.exe" move "$s\from" $At\got BLAKE3 0 skip bin $At\jobs 2>&1 | Out-String
    if (-not (Test-Path $At\got)) { New-Item -ItemType Directory $At\got | Out-Null; $j = & "$me\trial.exe" move "$s\from" $At\got BLAKE3 0 skip bin $At\jobs 2>&1 | Out-String }
    Say ((Whole $At\got\from $list) -eq 300 -and (Whole $At\share\from $list) -eq 300) 'a share has no Recycle Bin, so the originals stay' $j.Trim()
  }
  # Windows stops dead right after Hikyaku said that a copy is finished.
  'crash1' {
    if ($o = Been-Here 1) { $o | ? { $_ -isnot [bool] }; return }
    $list = Tree C:\t\src 7 3; $list | Export-Clixml C:\t\list.xml; New-Item -ItemType Directory -Force C:\t\dst | Out-Null; 'stopped right after the end of a copy' | Out-File C:\t\been-1.txt; Write-VolumeCache C; Stop-Dead
    & "$me\trial.exe" copy C:\t\src C:\t\dst BLAKE3 0 skip bin C:\t\jobs | Out-Null; if ($LASTEXITCODE -eq 0) { Dead-Now }; "BAD  not stopped, trial said $LASTEXITCODE"
  }
  # Looks at that, then stops dead in the middle of a move to another drive.
  'crash2' {
    if ($o = Been-Here 2) { $o | ? { $_ -isnot [bool] }; return }
    $list = Import-Clixml C:\t\list.xml; $n = Whole C:\t\dst\src $list
    Say ($n -eq 300) 'a finished copy survives a dead stop right after its end' "$n of 300 whole" | Out-File C:\t\been-2.txt
    Drive V ntfs 3000; $list = Tree C:\t\m 8 12; $list | Export-Clixml C:\t\list2.xml; New-Item -ItemType Directory -Force V:\to | Out-Null; "then stopped $Rounds ms into a move" | Out-File C:\t\been-2.txt -Append; Write-VolumeCache C; Write-VolumeCache V; Stop-Dead
    $p = Start-Process "$me\trial.exe" 'move C:\t\m V:\to BLAKE3 0 skip delete C:\t\jobs2' -PassThru -WindowStyle Hidden; $null = $p.Handle
    $end = [Diagnostics.Stopwatch]::StartNew(); while (-not (Test-Path V:\to\m\d2\*.bin) -and $end.ElapsedMilliseconds -lt 5000) { Start-Sleep -m 5 }; Start-Sleep -m $Rounds
    Dead-Now; 'BAD  not stopped'
  }
  'crash3' {
    if (-not (Test-Path V:\)) { Mount-DiskImage C:\t\V.vhdx | Out-Null; Start-Sleep 2 }
    $list = Import-Clixml C:\t\list2.xml; $sha = [Security.Cryptography.SHA256]::Create(); $lost = 0; $broken = 0; $there = 0; $left = 0
    foreach ($k in $list.Keys) {
      $a = "C:\t\m\$k"; $b = "V:\to\m\$k"; $is = { param($f) (Test-Path $f) -and [BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($f))) -eq $list[$k] }
      $x = & $is $a; $y = & $is $b; if ($x) { $left++ }; if ($y) { $there++ }; if (-not $x -and -not $y) { $lost++ }; if ((Test-Path $b) -and -not $y) { $broken++ }
    }
    Say ($lost -eq 0) 'nothing is lost after a dead stop in the middle of a move' "$left originals, $there copies, $lost lost, $broken copies with their final name aren't whole"
    $o = & "$me\trial.exe" resume C:\t\jobs2 2>&1 | Out-String; $code = $LASTEXITCODE
    if ($code -eq 3) { $o = & "$me\trial.exe" move C:\t\m V:\to BLAKE3 0 skip delete C:\t\jobs2 2>&1 | Out-String }
    $n = Whole V:\to\m $list
    Say ($n -eq 300 -and -not (Test-Path C:\t\m)) 'it finishes afterwards' "$n of 300 whole, resume said $code $o"
    Say (@(Get-ChildItem V:\to -Recurse -Force -File | ? Name -like '*-partial').Count -eq 0) 'no leftovers'
  }
}
