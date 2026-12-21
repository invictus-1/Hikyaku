# Hikyaku 0.2.0 · Local Windows x64 preview

**Use disposable data only.** A recovery file was quarantined during testing and a new destination was missing. The cause remains unresolved. Keep endpoint protection enabled. Read [File safety](safety.md) before a trial. This local archive is unsigned and has no installer or automatic updater.

## Check the package

1. Compare the SHA-256 of the ZIP with its separate .zip.sha256 file. In PowerShell use **Get-FileHash -Algorithm SHA256** followed by the quoted ZIP path. A matching checksum detects a change against that copy of the digest. It does not establish who built an unsigned program.
2. Extract into a **new, empty folder**. Keep every earlier version in its own folder. Compare the extracted files against SHA256SUMS.txt before launching. REVISION.txt identifies the source commit. New previews include LICENSE.txt and SOURCE.txt. DEPENDENCIES.json and THIRD-PARTY.txt cover the Windows Cargo graph, HashLib4CPP and the Microsoft loader. See the [distribution review](distribution.md).
3. For an offline smoke test from the extracted folder, run the PowerShell commands below. Exit code zero means the embedded BLAKE3 and SHA-256 test vectors passed. This check does not start the window or access your files.

~~~powershell
foreach ($line in Get-Content -LiteralPath .\SHA256SUMS.txt) {
    $digest, $name = $line -split '  ', 2
    if ($name -notmatch '^[A-Za-z0-9_.-]+$' -or
        (Get-FileHash -LiteralPath $name -Algorithm SHA256).Hash -ne $digest) {
        throw "Package mismatch for $name"
    }
}
$check = Start-Process .\Hikyaku-Windows.exe -ArgumentList '--self-check' -WindowStyle Hidden -Wait -PassThru
if ($check.ExitCode -ne 0) { throw "Self-check failed" }
~~~

## Trial and rollback

- The window uses Microsoft Edge WebView2. Open Hikyaku-Windows.exe and leave Explorer integration off. Start with a small verified copy to an empty, separate folder. Keep the original and compare the output independently.
- Before switching versions, finish or stop the active transfer, retain reports and recovery files, and close the current app. The waiting queue exists only in memory. Never run two versions against the same job.
- Job records live under %LOCALAPPDATA%\Hikyaku\Jobs. The WebView2 profile is under %LOCALAPPDATA%\Hikyaku\WebView2. Preferences use HKCU\Software\Hikyaku. These locations are shared between portable versions. Preserve records and settings before testing an upgrade. A new extraction alone does not isolate user data.
- To roll back, close the preview and launch the previously verified executable from its original folder. Use a separate Windows test account if you need isolated settings. Do not open newer jobs with an older executable. Keep the matching version to inspect its records. Switching executables does not undo a transfer.
- Leave partials, previous versions and retained originals in place. If anything is missing or a digest differs, stop and compare the independent manifest before doing anything else.
