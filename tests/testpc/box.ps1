# All of inside.ps1 but its dead stops, at the same time, each part with a folder and drives of its own. Only in the throwaway Windows
# (Security/fast/box.py), started by Security/fast/test.py: it makes and pulls drives, fills them and moves files.
#   powershell -File box.ps1 <folder with lib.exe, torture.exe and trial.exe> [rounds]
param([string]$Tools, [int]$Rounds = 3)
if ($env:USERNAME -ne 'WDAGUtilityAccount') { 'BAD  only in the throwaway Windows'; exit 1 }
$ErrorActionPreference = 'Stop'; $bad = 0; $clock = [Diagnostics.Stopwatch]::StartNew()
# What each part has to say: one line for each of its checks. A part that ends early is a fault, not a pass.
$parts = @(@{ n = 'engine'; d = 'L'; lines = 3 }, @{ n = 'pull'; d = 'U'; o = 'ntfs'; lines = 2 }, @{ n = 'pull'; d = 'V'; o = 'exfat'; lines = 2 }, @{ n = 'drives'; d = 'O'; o = 'ntfs'; lines = 4 },
  @{ n = 'drives'; d = 'P'; o = 'exfat'; lines = 3 }, @{ n = 'drives'; d = 'Q'; o = 'fat32'; lines = 3 }, @{ n = 'full'; d = 'R'; o = 'ntfs'; lines = 2 }, @{ n = 'full'; d = 'S'; o = 'exfat'; lines = 2 },
  @{ n = 'full'; d = 'T'; o = 'fat32'; lines = 2 }, @{ n = 'share'; d = 'X'; lines = 3 })
New-Item -ItemType Directory -Force C:\t\hk | Out-Null
# This Windows has no network at all, and then not even its own shares can be reached. Microsoft's own loopback adapter, which leads nowhere, is enough.
if (-not (Get-NetAdapter -ErrorAction Ignore)) {
  Add-Type -TypeDefinition @'
using System; using System.ComponentModel; using System.Runtime.InteropServices; using System.Text;
public static class Loop {
  [StructLayout(LayoutKind.Sequential)] struct Dev { public int size; public Guid type; public uint inst; public IntPtr more; }
  [DllImport("setupapi.dll", SetLastError=true)] static extern IntPtr SetupDiCreateDeviceInfoList(ref Guid type, IntPtr w);
  [DllImport("setupapi.dll", SetLastError=true, CharSet=CharSet.Unicode)] static extern bool SetupDiCreateDeviceInfoW(IntPtr h, string name, ref Guid type, string text, IntPtr w, int flags, ref Dev d);
  [DllImport("setupapi.dll", SetLastError=true, CharSet=CharSet.Unicode)] static extern bool SetupDiSetDeviceRegistryPropertyW(IntPtr h, ref Dev d, int what, byte[] b, int n);
  [DllImport("setupapi.dll", SetLastError=true)] static extern bool SetupDiCallClassInstaller(int what, IntPtr h, ref Dev d);
  [DllImport("newdev.dll", SetLastError=true, CharSet=CharSet.Unicode)] static extern bool UpdateDriverForPlugAndPlayDevicesW(IntPtr w, string id, string inf, int flags, out bool restart);
  static void Ok(bool b) { if (!b) throw new Win32Exception(); }
  public static void Add() {
    var net = new Guid("4d36e972-e325-11ce-bfc1-08002be10318"); var h = SetupDiCreateDeviceInfoList(ref net, IntPtr.Zero); var d = new Dev(); d.size = Marshal.SizeOf(d); bool r;
    Ok(SetupDiCreateDeviceInfoW(h, "Net", ref net, null, IntPtr.Zero, 1, ref d)); var id = Encoding.Unicode.GetBytes("*MSLOOP\0\0"); Ok(SetupDiSetDeviceRegistryPropertyW(h, ref d, 1, id, id.Length));
    Ok(SetupDiCallClassInstaller(0x19, h, ref d)); Ok(UpdateDriverForPlugAndPlayDevicesW(IntPtr.Zero, "*MSLOOP", Environment.GetEnvironmentVariable("windir") + "\\inf\\netloop.inf", 0, out r));
  }
}
'@
  try { [Loop]::Add(); for ($i = 0; $i -lt 100 -and -not (Get-NetAdapter -ErrorAction Ignore | ? Status -eq Up); $i++) { Start-Sleep -m 200 }; Restart-Service LanmanWorkstation -Force -ErrorAction Ignore; "     a loopback adapter: $((Get-NetAdapter | % { "$($_.InterfaceDescription), $($_.Status)" }) -join '; ')" }
  catch { "     no loopback adapter: $_" }
}
foreach ($p in $parts) {
  $part = $p.n; if ($p.o) { $p.n += " $($p.o)" }; $at = "C:\t\hk\$($p.n -replace ' ')"; $p.log = "$at.txt"; $p.shown = 0; $p.good = 0
  $p.run = Start-Process powershell "-NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\inside.ps1`" $part $Rounds -Tools `"$Tools`" -At $at -Letters $($p.d * 3) -Only `"$(if ($p.o) { $p.o } else { 'ntfs exfat fat32' })`"" -RedirectStandardOutput $p.log -RedirectStandardError "$($p.log).err" -WindowStyle Hidden -PassThru
  $null = $p.run.Handle; Start-Sleep -m 700                          # diskpart takes one at a time
}
while ($true) {
  $busy = @($parts | ? { -not $_.run.HasExited })
  foreach ($p in $parts) {
    $all = @(Get-Content $p.log -Encoding Default); if (-not $busy.Contains($p)) { $all += '' }
    for (; $p.shown -lt $all.Count - 1; $p.shown++) { $l = $all[$p.shown]; if ($l -match '^OK ') { $p.good++ } elseif ($l -match '^BAD ') { $bad++ }; if ($l.Trim()) { if ($l -match '^(OK|BAD) ') { $l -replace '^(OK|BAD) +', "`$1  $($p.n): " } else { "     $($p.n): $l" } } }
  }
  if (-not $busy.Count) { break }
  if ($clock.Elapsed.TotalSeconds -gt 600) { foreach ($p in $busy) { "BAD  $($p.n): not done after 600 s"; taskkill /F /T /PID $p.run.Id | Out-Null }; exit 1 }
  Start-Sleep -m 300
}
foreach ($p in $parts) { if ($p.good -ne $p.lines) { "BAD  $($p.n): $($p.good) of its $($p.lines) checks passed"; $bad++; Get-Content "$($p.log).err" | Select-Object -Last 8 } }
"     $([int]$clock.Elapsed.TotalSeconds) s, $Rounds rounds"; exit [int]($bad -gt 0)
