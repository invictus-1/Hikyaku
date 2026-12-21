![Hikyaku 飛脚 — Verified file transfers for Windows](docs/banner.png)

# 飛脚 Hikyaku

Hikyaku copies files in parallel and reads each copy back before giving it its final name. Drop in files and folders, choose a destination, and watch copy and verification progress in one window.

**Windows x64 · 0.2.0 preview** &nbsp; [Build](#build-on-windows) · [File safety](docs/safety.md) · [Checksums](#checksums) · [Benchmarks](docs/benchmark.md) · [Roadmap](ROADMAP.md) · [Engineering notes](docs/notes.md)

**Distribution on hold.** Only limited tests with disposable data have resumed. Endpoint protection quarantined a recovery file during local conflict tests. The corresponding new destination was also missing after the run. The cause has not been established. Do not run this preview on personal files or restore quarantined items on the strength of these benchmark results. There is no signed release.

See the [local preview and rollback guide](docs/preview.md) for package verification and the [release checks](docs/notes.md#20-december-2026--portable-preview) for test coverage. There is no public preview ZIP.

**Interrupted transfers** · Recovery offers **Inspect** on interrupted jobs with recorded checksums. Inspect checks saved paths and leaves the job open. Resume can write files. Review the [inspection limits](docs/safety.md#inspecting-an-interruption) and [remaining validation](docs/final-validation.md) before testing.

## Using Hikyaku

1. Choose **Copy**, **Move** or **Test**. Drop files into the window, paste a file selection with Ctrl + V, or use the pickers.
2. Select an existing destination folder for a copy or move. If filenames collide, choose **Skip existing**, **Keep both** to number the incoming copies, or **Replace & back up** to retain the previous versions. The choice applies to the listed conflicts.
3. Choose a checksum. BLAKE3 is the default. Test mode can also compare a single file with an expected digest.
4. Press Start. Pause or stop between chunks. Open **File report** to see hashes, retained paths and errors. Save a JSON report before starting another transfer.

### Copy queue

Use **Queue copy** for each verified copy, then open **Queue** to review destinations, change the order, remove waiting jobs or start the batch. **Hold after current** lets a transfer finish. If a file fails, is skipped or you stop a job, the remaining copies wait for you. Opening a dialog at completion also holds the queue. Choose **Run queue** to continue. Moves, unverified copies and automatic replacement of older files require a separate transfer.

Waiting jobs are in memory. Closing the app discards them after confirmation. Only started jobs have recovery records. To save a report before the next job starts, hold the queue first.

### Recovery

**Recovery** lists interrupted transfers and jobs with unfinished files. Choose Resume to retry the unfinished items in the saved plan. Files of at least 1 MiB can reuse a matching partial after checking its identity and comparing every saved byte with the source. Smaller files restart. Recovery always verifies the finished copy.

**Find a transfer** by filtering interrupted, verified or unavailable records. Search the loaded records by source, destination, algorithm or job ID. Recovery starts with up to five recent completed jobs with saved checksums. Choose **Load older transfers** to search further back. Review all source paths and the destination before confirming. If the record changes, reopen Recovery to review the new version.

**Recheck** reads destinations, retained move originals and previous versions with saved checksums. It checks the primary data and named streams independently. Resume runs the same checks on completed entries before continuing an interrupted job. A failed check blocks the retry and identifies the affected path in the file report.

If a move is interrupted after publishing the destination, Resume checks the recorded destination, recovery copy and any saved previous version. When all required checks pass and the original name is unoccupied, it can finish the journal without moving the file again. Ambiguous cases stay open for review.

**Move keeps a recovery copy.** Each source file is renamed in its original folder only after its copy has been verified and published. This leaves the original folders and uses space on both drives. Read [how recovery works](docs/safety.md) before using Move.

The three themes are Pine, Dusk and Snow. Choose one in Settings. Hikyaku remembers the theme for your Windows account.

## Explorer paste chooser

In Settings, choose **Explorer Ctrl + V**. It starts off and resets on exit. Leave Hikyaku open or minimized.

- **Ask each time** offers Explorer, Hikyaku, or Hikyaku with replacement of older versions.
- **Automatically copy and move with Hikyaku** starts a verified copy for Ctrl+C or a recovery move for Ctrl+X when you paste into a supported folder. Both use BLAKE3. If files already exist, the app pauses for a decision before copying. Ambiguous clipboard actions and active selections in the app still get a chooser. Starting a move manually requires confirmation.

[Explorer integration notes](docs/explorer.md) describe the proposed context menu and right-drag commands. Neither is installed in this preview.

This preview handles one transfer at a time. The shortcut is registered while eligible, so very fast focus changes or another clipboard utility can interfere. It does not replace right-click Paste, drag-and-drop between Explorer windows, or operations initiated by other apps. Use the standard Explorer menu for unsupported locations. A live two-file paste and Explorer fallback passed on Windows 11. Automatic copies to the second tab, Keep both, Cancel and changed-selection checks also passed in a [two-tab trial](docs/explorer.md#two-tab-copy-trial). If another shell extension handles Paste, its own chooser can appear after selecting Explorer. Live automatic cut and desktop pastes, other tab layouts and other Windows builds still need testing.

Hikyaku matches the focused file pane to its exact Explorer view and checks that the pane is still in front in its window. It compares the request with its original file list, destination, copy or cut action and clipboard sequence before starting. It checks the folder and clipboard again after conflict review. If either changed, paste again into the intended folder.

## Updates

Open **Settings → Check for updates** to see the installed version, last successful check and latest stable version. **Check now** works even with daily checks turned off. **View release** opens the [GitHub releases page](https://github.com/invictus-1/Hikyaku/releases) in your browser. Hikyaku does not install updates automatically.

Daily checks and file reminders are on by default and can be switched off separately. While open or minimized, Hikyaku checks the public GitHub API over HTTPS. When an update is available, copying or cutting files can show a six-second reminder in the lower-right corner of the active monitor, at most once a day. Click the notice to view releases or use × to dismiss it.

Turning reminders off closes an active automatic notice in that window. A manual preview stays available. Windows running this version in the same session share both switches and the daily reminder limit. Opening the update panel refreshes the saved choices. A check dated in the future or at least seven days old is marked expired and cannot trigger a reminder.

If Hikyaku cannot read or save the settings, automatic checks and reminders pause in that window. **Check now** still works. Reopen the update panel to retry reading the saved choices. If an earlier settings record is damaged or incompatible, Hikyaku leaves it intact.

Use **Preview** to try a labelled sample without changing your reminder schedule or opening a browser. Windows can suppress it during full-screen use. The reminder checks for the Windows file clipboard format without reading file names or contents. A copy or cut never triggers a network request. Closing Hikyaku stops both features. There is no background service or startup entry.

## Checksums

[57 selectable variants](src/hash.rs) cover BLAKE3, BLAKE2b / BLAKE2s, XXH3, XXH64, XXH32, CRC-32, CRC-32C, CRC-64, Adler-32, SHA-1, SHA-2, SHA-3, Keccak, RIPEMD, Streebog, Whirlpool, Tiger, Tiger 2, SM3, GOST94, MD2, MD4, MD5, Grindahl, Panama and RadioGatun.

Use BLAKE3 for routine verification or SHA-256 to compare a published SHA-256 checksum. Fast non-cryptographic and older hashes are for compatibility and accidental errors. Matching two hashes does not establish who supplied a file. **Off** skips read-back and is available only for copies without replacement. Reports use JSON.

### Portable checksum lists

1. After a successful verified transfer or a Test, open **File report → Save checksums**. Choose a new filename. For a copy or move, the paths start at the destination. For tests, select a single folder or files in the same directory.
2. To check those files later, choose **Test → Folder**, select the corresponding root folder and use **Load list**. Confirm the algorithm before selecting **Verify list**. The extensions `.sha256`, `.sha512`, `.b3` and `.md5` preselect a matching algorithm.
3. Check the report for missing files or mismatches. Names are case-sensitive. Only listed primary file streams are checked. Extra files are ignored. Use **Recovery → Recheck** for named streams and retained copies.

The list uses UTF-8 with one hex digest, a space, then an asterisk or another space followed by a relative filename per line. The importer accepts a UTF-8 BOM, comment lines starting with `#`, either Windows or Unix separators and lists up to 32 MiB. Absolute paths, parent traversal, alternate streams and duplicate names are rejected. The folder scan still applies the [ordinary-file safety rules](docs/safety.md). A checksum list cannot authorize a copy, move or replacement.

## Performance

Rust workers process files in parallel, largest first. Automatic mode checks the source and destination storage. It starts with one worker on drives reporting seek penalties, two for removable, remote or unknown volumes, three for verified SSD jobs and four for verified NVMe jobs, subject to available CPUs and files. Copy-only jobs on solid-state storage can use all available logical processors. The manual worker setting has no fixed application ceiling. Set it to 1 to disable parallel hashing as well.

More workers can slow a single disk down. Try 1–2 for a mechanical disk or a busy share, then measure on your own hardware. The live graph tracks bytes processed, including read-back. The final speed is payload bytes divided by elapsed time.

In the [75-run Windows Shell and TeraCopy comparison](docs/benchmark.md), Hikyaku had the lowest copy-only median for each workload on one Windows 11 NVMe system. With BLAKE3 read-back, Hikyaku led on small files and the 1 GiB file. TeraCopy led on mixed files. Open the [offline comparison chart](docs/compare.html) in a browser to inspect all five trials per mode, CPU time and peak memory. The smaller [throughput smoke test](tests/files.rs) creates a 256 MiB test file and compares it byte for byte.

Between [two NVMe drives](docs/benchmark.md#two-nvme-drives), Hikyaku led copy-only operations across three workloads. TeraCopy led verification on [small and mixed files](docs/cross-volume.html). In a separate build, Hikyaku led verification on [one 1 GiB file](docs/cross-large.html), with a median of 2.412 seconds versus 3.679 for TeraCopy. All 36,025 outputs matched independent SHA-256 checks twice. Both charts separate operation time from process lifetime.

On a slow USB flash drive, Hikyaku's median verified operation took 1.503 seconds versus 1.906 for TeraCopy. Windows Shell led copy-only operations at 1.123 seconds. These short tests used a 4.70 MiB sample. See the [USB measurements and limits](docs/benchmark.md#usb-comparison) and [offline chart](docs/usb.html).

## Build on Windows

Install stable Rust for the x64 MSVC target, Visual Studio C++ Build Tools with the Windows SDK, and the Microsoft Edge WebView2 Runtime. The UI is embedded in the executable. Node.js is only needed for the optional [artwork generator](tools/art.cjs).

```powershell
cargo check --locked
cargo test --locked --test recheck
cargo test --locked --bin Hikyaku-Windows
```

These are limited development checks. Keep live move and replacement testing on hold during the [investigation](docs/notes.md). Tests write to a unique location under `local/` and retain fixtures. The optional speed test uses roughly 1 GiB. Run on NTFS for alternate data stream coverage.

## Project

The transfer engine and desktop host are Rust. The [Windows bridge](native/windows.cpp) resolves shell folders and renames open files by handle. [HashLib4CPP](vendor/README.md) supplies five legacy compatibility options. See [safety and limitations](docs/safety.md) before using the preview on important data.

*Hikyaku* (飛脚) means courier. The [social preview artwork](docs/social.png) and README banner share the app's folded bird and mountain landscape.

## License

Hikyaku's original code is licensed under the [GNU General Public License, version 3 only](LICENSE) (`GPL-3.0-only`). You may redistribute and modify it under that version of the GPL. Hikyaku is provided without warranty, including the implied warranties of merchantability and fitness for a particular purpose.

Third-party components retain their own licenses. See [vendor notices](vendor/README.md) and the [distribution checklist](docs/distribution.md).
