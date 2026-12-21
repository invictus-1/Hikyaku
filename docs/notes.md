# Hikyaku engineering notes

[Roadmap](../ROADMAP.md) · [File safety](safety.md) · [Benchmark report](benchmark.md)

## 21 December 2026 · Large transfers between two NVMe drives

**Results** · The [1 GiB comparison](benchmark.md#one-1-gib-file) at `afbb340ca82b` ran five rotating rounds. Each output passed an independent SHA-256 comparison and a separate reread. Hikyaku had the lowest median in both modes on this workload. The range includes the slower final verified trial for each application. The small and mixed trials used an earlier helper and remain separate. TeraCopy led both of those verified workloads.

**Audit** · The new [cross-drive audit](final-validation.md#5-storage-matrix) matched the original logs, paired tickets and destination volume. It regenerated the reference data and matched 30,000 small, 6,000 mixed and 25 large outputs. A linked file with multiple names now fails the benchmark inventory check. The default boot-time guard rejected the current session as expected. The recorded result used the explicit same-session option. A post-restart check and separate first-read measurements remain open.

**Report** · Ten benchmark tests passed. All 36 interactive views agreed with the timing logs. The new chart worked offline in Chromium at 390, 720 and 1,180 pixels. The report generator checks for one helper per comparison, the five-position rotation and consistent media and cache conditions.

**Upgrade trial** · Windows Sandbox returned `0x8007041D` on two launches. The guest trial produced no results. Windows denied live service and event log queries, so the failing dependency is unknown. The fresh-account upgrade and rollback remain open. No service, Windows feature, security or Explorer configuration was changed.

## 21 December 2026 · Recovery history and upgrade tests

**Recovery** · The first page includes unfinished jobs even when they predate all five recent completed transfers. Additional pages load older verified jobs. Filters and search apply to loaded records. A locked or damaged job can appear as unavailable without hiding the rest. Confirmation shows all selected sources and the destination. A BLAKE3 digest of the reviewed journal binds each desktop action to that record. A stale review stops before file work begins.

**Checks** · 77 selected Rust release tests, formatting, Clippy with warnings denied and the desktop JavaScript tests passed. The new cases covered 12 verified records across three pages, an unverified transfer, an older interruption, locked and damaged journals, invalid page requests and stale reviews for Inspect, Resume and Recheck. The stale Resume case left the journal unchanged and the pending destination absent.

**Accessibility** · Keyboard and layout checks passed for two window sizes, three themes and three scales from 100% to 200%, plus forced colors. Hidden WebView2 exposed 20 expected controls to Windows UI Automation at 150%. A separate visible Narrator sample logged focus on Inspect, Resume, Recheck and a long route ending in finish.txt. The listener reported that the sample seemed to work. There was no recording or word-by-word confirmation.

**Older transfers** · An engine built from `04ac0ca617e4` created two completed copies and one interrupted transfer using the [trial helper](../examples/upgrade_trial.rs). The current, older and current engines each ran read-only Recheck and Inspect. Independent checks after each pass matched SHA-256 for eight files and the contents of four Zone.Identifier streams. The blocked input had no destination. This trial did not exercise Windows account setup, preference migration or rollback of an installed app. The [fresh account trial](final-validation.md#3-local-package-and-clean-account) remains open.

## 21 December 2026 · Verified copy tuning

**Small files** · For Skip and Keep both copies, Hikyaku checks the open source handle for one unnamed data stream of the expected size. The [Windows stream record layout](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_stream_info) specifies the alignment, byte count and next-entry offset. An unsuccessful query, unexpected size or name, extra entry or insufficient space falls back to full enumeration. Moves, replacements and recovery checks still use the existing enumeration. The program retains every flush and destination read-back.

**Large files** · The pipeline now borrows the worker's block and allocates one spare. Tests exercised a final short block, a failed write, another read using the same buffer, pausing and cancellation. The [paired results](benchmark.md#verified-transfer-optimizations) show an 8 MiB reduction in median peak working set. The NVMe worker counts stay unchanged.

**Evidence** · 75 selected release tests, formatting, Clippy with warnings denied and seven benchmark tests passed. Tests included an ordinary file with up to 12 named streams and a verified copy and recheck with an empty stream, a Unicode stream name, a multi-block stream and Zone.Identifier. A separate SHA-256 check covered 325 file-test outputs, in addition to the 49,216 benchmark copies. The new measurements are from this session. A post-restart audit remains open. No new live moves, replacements, Explorer routing, security changes or public binaries were part of this pass.

## 21 December 2026 · Package and rebuild

**Build** · The local unsigned x64 preview and its source kit both identify [04ac0ca617e4](https://github.com/invictus-1/Hikyaku/tree/04ac0ca617e4851d866bb77e5bba4b8379c00883). Both ZIP sidecars, internal inventories and CRC checks passed. The Windows archive contained nine entries. The source archive contained 105 project files matching the Git objects, 133 registry archives matching Cargo.lock and two records. The previous executable stayed byte-for-byte intact. No previous code ran during packaging.

**Rebuild** · A separate offline release build from the extracted project used a fresh build directory and the populated Cargo cache. Both executables passed the offline BLAKE3 and SHA-256 self-check. Each was 2,666,496 bytes. The 24 differing bytes were confined to PE and debug timestamps and the CodeView identifier. Code and resource sections matched exactly. The build is not byte-reproducible. This check does not establish a fresh-account upgrade or resolve the [distribution questions](distribution.md).

**Additional file tests** · Seven more release tests passed, bringing the selected Rust suites to 71 before the separate desktop and online checks. They exercised an alternate data stream, locked input, stopping and overlap rejection, checksum mismatch, a 160-worker tree copy, eight competing writers to a new destination and a 256 MiB copy with each of BLAKE3, XXH3-128 and verification off. A separate SHA-256 audit matched 325 outputs. The directory tree retained an empty directory and the stream test retained the original Zone.Identifier bytes. Timing during compilation was excluded from the benchmark comparison.

The portable archives remain local. No signing, public binary release or change to endpoint protection was performed.

## 21 December 2026 · Final validation

**Scope** · The first validation pass used the 6f19864 changes, formatting fixes and updated test harnesses. The [remaining checks](final-validation.md) include a clean account, live Explorer routing, more hardware and release delivery. The missing-file investigation still blocks release.

**Automated results** · The selected release run passed 64 Rust tests across the library, desktop binary, legacy, manifest, recheck and recovery suites. It covered an interrupted process, damaged partial, same-length file substitution, safety stop and read-only inspection. Formatting, Clippy with warnings denied, the window suite, six benchmark tests, 19 keyboard and display configurations and nine chart combinations per report passed. The online check found no stable release. The 20-file Explorer trial matched regenerated SHA-256 data at the ready stage twice. No live paste was performed.

**Open NTFS check** · Windows returned error 5 when creating a second name for a synthetic partial. The test stopped before invoking Resume. The identity unit test rejected multiple links and a zero file ID. Repeat the real hard-link substitution test on a suitable isolated NTFS system.

**Accessibility** · At 150% scaling the hidden WebView2 test identified 15 controls across settings, the conflict dialog, progress and recovery, including Inspect, Resume and Recheck with their expected routes. Hidden notification geometry passed at 96 and 144 DPI. The first spoken trial was inconclusive. With Narrator Home minimized, the isolated dialog logged focus on Cancel, Skip existing, Replace & back up and Keep both at 0.2, 3.9, 7.7 and 11.6 seconds. A listener confirmed all four clearly. No audio was recorded. This covers one conflict dialog. Recovery speech, long paths and full upgrade and rollback still need testing.

**Performance** · [Two NVMe drives](benchmark.md#two-nvme-drives) produced 50 warm trials and two successful independent checks of all 36,000 destinations. TeraCopy led verified operation times on both workloads. A post-restart audit of these new transfers is still due.

**Recovery and file safety** · Added a read-only Inspect action for eligible interrupted records. It checks recorded paths even if the original file still exists and Resume would be unsafe. Added checks on backup, restored, replacement and retained paths while the file handles remain open. A failed identity or size comparison requests a safety stop and retains the reason. Ordinary copies to new paths do not take the additional publication checks.

**Explorer and storage** · Prepared unique final fixtures with independent incoming and previous references, plus read-only checks after each manual action. The cross-volume benchmark uses the original deterministic workloads, explicit output budgets and separate warm and post-restart modes. No external drive, live clipboard or Explorer integration is needed for development.

**Distribution** · Selected GPL-3.0-only for Hikyaku's own code. Added original Microsoft WebView2 license and notice files and prepared the static library pin, dependency inventory and source bundle tool. Review the [distribution limits](distribution.md) before any public binary. The prior preview remains unsigned and local.

## 21 December 2026 · Update preferences across windows

**Issue** · A settings read or parse failure previously enabled both defaults. A second running window could also write its old switch values when finishing a check. Only an absent registry value now receives first-run defaults. Invalid data stays intact. A failed save pauses automatic checks and reminders in that window until the update panel is reopened. Manual checks remain available.

**Shared settings** · Each window changes only the switch the user selected. A short [Windows mutex](../src/update_store.rs) coordinates settings reads and writes in the same session, including the daily reminder decision. Network requests and browser launches happen outside the lock. A newer request takes precedence over a late response. Other windows reread preferences before showing a notice and on opening the update panel. Close older builds before switching versions.

**Evidence** · The [offline tests](../src/updates.rs) used a copy of the first preview's settings format in memory. Both opt-outs survived a manual check and a simulated restart. Other cases covered two windows, out-of-order responses, a withdrawn release, five unreadable or incompatible records, write failure, offline checks, future and expired dates, busy-desktop suppression and the shared daily limit. A separate native test verified mutex contention and release on two threads without reading or writing the registry. The hidden WebView2 test passed at 150% scaling. All 19 keyboard and display configurations kept the manual check accessible while automatic settings were paused.

**Remaining trial** · The live GitHub check returned no stable version. Once distribution is approved and a stable release exists, use an older verified build on an isolated Windows account. Confirm that a manual check finds that version, turn reminders on and minimize the window. Copy a disposable file in Explorer and verify one non-activating notice. Cut another disposable file without pasting and check for no duplicate. Restart the app and confirm the cooldown persists. Check that the new build no longer offers the installed version. No stable release, real clipboard event or live account upgrade was used for this batch.

## 21 December 2026 · Windows accessibility and older jobs

**Native window** · An isolated WebView2 loaded the embedded page in a hidden 774 × 584 window at 150% scaling. The test used a fresh profile, requested renderer accessibility and intercepted page commands without dispatching transfers, changing preferences or listening for pastes. It selected Pine, Dusk and Snow and opened the update dialog in each theme. Windows UI Automation saw 14 expected controls across Settings, conflict review, stopped progress and Recovery. The stopped progress bar exposed a value of zero on a 0–100 range.

The hidden top-level window exposed no children through UI Automation. The [native test](../src/window_tests.rs) now locates the WebView2 renderer inside its own window and checks its process ID before [reading controls](../tests/controls.ps1). Recovery descriptions were missing from the Windows help text. Each action now includes the job summary and route in its accessible name. Windows exposed the expected source, algorithm and destination for both actions.

**Keyboard** · [Offline Chromium](../tests/accessibility.py) passed 18 combinations of three themes, two window sizes and three display scales plus a forced-colors run. A simulated cut presented 24 conflicts with Cancel focused. Shift+Tab entered the list, End reached the final item, and Escape canceled exactly once. Three recovery buttons exposed distinct names. The page security policy stayed enabled.

**Upgrade safety** · [Legacy tests](../tests/legacy.rs) supplied two-file plans with an unverified backup, a reviewed conflict missing source identity, or a move missing source identity. Recovery listed all three as unavailable. Direct Resume dispatched zero items and left each journal byte-for-byte unchanged. An independent SHA-256 check matched all nine source and backup files with no unexpected destination. A separate interrupted replacement still restored the verified original after its source changed.

**Repeat** · Run `cargo test --locked --release --bin Hikyaku-Windows window_tests::hidden_webview -- --ignored --exact --nocapture` on Windows with WebView2 and Windows PowerShell. Run `python -B tests/accessibility.py` with Playwright and its Chromium headless shell. The hidden test retains its own profile under `local`. The GitHub connection check returned no public stable release.

**Still open** · On an available test desktop, check the spoken order with Narrator, including long paths, Cancel, Skip, the backup choice, progress and both recovery actions. In a clean test account, launch the previous portable build, set a theme, make a disposable verified copy, close it and preserve its records. Launch the new build alongside the previous extraction. Check the theme, recheck the old copy, compare independent checksums, then test rollback without opening a newer job in the older app. No live cut or desktop paste was attempted in this batch.

## 21 December 2026 · Minimized reminders and conflict review

**Visible samples** · A manual Windows test minimized the native Hikyaku window and sent a synthetic file-selection event with reminders disabled. No automatic reminder or update check ran. The test used the production window builder and notification renderer without initializing WebView2 or opening the clipboard. Two labeled manual samples used different layout sizes on the same monitor. The 356 × 76 sample faded out in 6.36 seconds. The 534 × 114 sample closed after a test click on × at 1.61 seconds. Both kept a 16 logical pixel inset from the work area, refused a duplicate notice, and left the host minimized. Foreground window and clipboard sequence stayed unchanged.

**Limits** · Windows reported busy. Only the explicit test samples were shown. Normal delivery and Settings previews continue to respect the Windows notification state. The next release test needs a real stable release and an older installed build.

**File changes during review** · A matching length and last-write timestamp alone could identify a substituted source as the scanned file. Moves now record the source identity during planning. Copies with conflicts under Ask or Replace older capture it before review or dispatch. The worker compares file ID, volume and [Windows change time](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_basic_info) on its open source handle before staging. Ordinary copies to empty destinations avoid the extra source handle. Replace older also revalidates the destination identity before renaming the prior version.

The [isolated regression tests](../src/replacement_tests.rs) retained both inputs and the existing destination when a source was swapped for one with the same size and modification time. Replace and Keep both each rejected the swap before writing data, including on Resume. An older substituted destination was refused. An unchanged older destination was replaced with its previous version retained and rechecked. The cut test exercised planning and journal serialization only.

An independent Python check compared the retained source, destination, partial and backup files against expected names, lengths and SHA-256 digests. All 46 files across 14 cases matched.

## 21 December 2026 · Post-restart audit

The read-only audit ran after a normal Windows restart. All five published NVMe timing logs matched the local datasets and predated the estimated boot time. The audit regenerated the expected data independently and compared paths, file lengths and primary-stream SHA-256 digests. All sources and 60,993 outputs passed across 155 runs.

| Retained NVMe dataset | Runs | Outputs checked |
| --- | ---: | ---: |
| Conflict review | 75 | 36,025 |
| Automatic copies | 15 | 7,205 |
| Worker sweep | 36 | 8,640 |
| Paired builds | 20 | 4,800 |
| Phase measurements | 9 | 4,323 |

**Device trials** · The separate NVMe and reconnected USB trials matched 384 and 684 completed copies respectively. This brings the combined total to 62,061. The USB figure includes 300 files from the five-mode comparison. All six stopped partials matched their source prefixes with no final names. Hikyaku also rechecked 384 distinct destinations per device against their saved BLAKE3 records. Those 768 are already included in the total.

**Explorer and recovery** · The two-tab Explorer fixture matched all 16 expected files including the extra numbered copy. A separate SHA-256 check covered seven complete serial test batches with nine replacement, eight interrupted-publication and two recheck cases each. The 133 scenarios matched 357 primary files and 14 expected named streams. This includes intentionally altered data and absent paths from negative tests. The recovery check compared the expected end states without resuming any jobs.

**Local preview** · The archive from `e687ecd` matched its pre-restart SHA-256. The internal checksums, revision, ZIP CRC and both extracted test copies also passed.

**Limits** · This covered retained test data after one normal restart and a USB reconnection. Power loss and removal during an active transfer remain untested. The earlier quarantine and missing destination were outside these datasets. That incident remains unresolved.

## 20 December 2026 · USB comparison and reminder checks

**Device comparison** · [Five rounds on a flash drive](benchmark.md#usb-comparison) produced 300 copies across Hikyaku, the Windows Shell and TeraCopy. The independent reread matched 684 completed files and three partial prefixes including the earlier worker trial. Total retained payload was 279.86 MiB. Hikyaku led the verified median and Windows Shell led copy-only. All 18 views of the two offline charts matched their logs.

**Reminder behavior** · Turning reminders off dismisses an automatic notice immediately. The cooldown stops subsequent notices without dismissing the current one. A manually requested sample remains independent. A future-dated last check cannot trigger an automatic reminder. Clipboard events leave the scheduled check time unchanged.

**Desktop coverage** · Hidden native windows passed on both displays at 144 DPI and in a 96 DPI compatibility context. Checks exercised cooldown, disabling, preview dismissal, close-button behavior, focus and clipboard sequence. Windows continued to report busy. A visible reminder with Hikyaku minimized, additional physical scaling settings and an actual newer stable release still need testing.

**Retained files** · The [read-only audit](benchmark.md#checking-retained-nvme-results-after-a-restart) rejected a post-restart claim during the original boot. A separate ordinary reread matched all 60,993 output files across 155 runs and their sources against regenerated SHA-256 data. Coverage is limited to the five published NVMe suites and their primary streams. No restart, power loss or removable-media disconnect was simulated.

## 20 December 2026 · Removable drive validation

Windows opened the USB folder and returned its normalized NT device path and volume-relative name. Translating the same handle into DOS and volume GUID names failed with error 5. The cause of that translation failure is unknown. No changes were made to Windows access rules or endpoint protection.

The [resolver](../src/paths.rs) first uses normal canonicalization. On access denial for a fully qualified removable-drive path only, it requests two normalized forms with [GetFinalPathNameByHandleW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew). It compares the root device, exact relative path, volume serial and reopened file identity. Ancestor handles reject reparse points during validation. The device name is only used for comparison. Ambiguous spelling or any missing evidence stops the operation.

The [USB trial](benchmark.md#removable-ntfs) passed on the original empty test directory. The follow-up rechecked the recorded digests and the original spelling against the reopened path. Normalized paths identify an item at check time. A drive letter could still be reassigned after removal. Do not disconnect an active drive.

## 20 December 2026 · Portable preview

**Scope** · Source and documentation only on GitHub. Keep the unsigned Windows x64 archive local. The [preview guide](preview.md) describes checksum checks, separate extraction and rollback. Run `python -B tools/preview.py --previous <old-exe>` from a clean commit with the locked dependencies cached. It creates a new ZIP and a separate SHA-256 file under dist. The test extracts into a fresh folder, validates all eight entries against the inputs and runs the new executable's offline self-check twice. It compares the earlier executable byte for byte without launching it. A live profile upgrade or downgrade still needs isolation.

**Recovery** · Two wire-format tests use the first 0.2 record layout without a destination identity. An unfinished plain plan resumed, retained its original journal prefix and passed Recheck. An interrupted publication without a digest was blocked. A closed record without proof was excluded from verified history.

**Window** · Automated keyboard tests ran with simulated IPC in offline Chromium 131 at 650 × 530 and 774 × 584 logical pixels. All three themes passed at 100%, 150% and 200% device scale. An additional forced-colors run passed. The checks cover nested settings, Escape, tab order, progress semantics, pause, stop confirmation and focus after completion. Run `python -B tests/accessibility.py` with Playwright and its Chromium headless shell. Installed Edge failed to launch in this environment. Native screen reader output, actual monitor transitions and Windows WebView2 scaling still require live checks.

**Dependencies** · The local RustSec snapshot checked 319 locked packages against 1,663 advisories for Windows x64 without a vulnerability report. The offline scan excluded yanked-package checks. The local package includes notices for 133 target-graph Cargo dependencies and HashLib4CPP. Three packages use [upstream license text](../vendor/README.md#webview2-rs). No project license or signing identity was assumed. Review native redistribution terms before shipping.

**Storage** · The first preview completed the [NVMe trial](benchmark.md#small-device-trial). USB validation was resolved in the subsequent build above. Post-restart checks remain outstanding.

## 20 December 2026 · Explorer tab routing

**Finding** · A live paste in the second Explorer tab proposed a file in the first tab as the destination. Conflict review caught the self-copy and the trial was canceled. The resolver now captures the focused file pane, matches the exact Shell view and revalidates its position and folder at each handoff. See the [two-tab reproduction](explorer.md#two-tab-copy-trial).

**Live checks** · Automatic Ctrl+C and Ctrl+V, verified read-back, Keep both, Cancel, a tab change during conflict review and a clipboard change in the same tab passed in the Windows app. One keyboard copy attempt did not change the pending selection. The following Keep both choice created an additional numbered copy. Using Explorer's Copy command changed the clipboard and blocked the stale operation. Two independent audits of the retained trial checked 16 primary streams, including every original and numbered copy. A negative check without the extra expected copy rejected the unexpected filename.

**Limits** · The separate focused-folder test process got access denied from the Shell COM service. Live checks used the app itself. The cut fixture was selected with Ctrl+X. The live paste did not run because the environment blocked a move that could remove the source name. The original remained intact. A copy selection replaced the pending cut. Both test windows were closed and automatic routing ended. The desktop destination and an actual move remain unverified. The visible reminder was still suppressed by Windows. No benchmark results were collected under concurrent load. The earlier datasets still await a normal restart.

**Build** · Five focused Rust tests, the simulated UI suite, formatting, all-target Clippy and the release build passed. The cut test exercises an in-memory file selection, explicit move flags and stale clipboard rejection without dispatching a transfer. The release build was rebuilt after extracting the existing clipboard flag decoding into a testable constructor. No release was published.

## 20 December 2026 · Copy queue, manifests and replacement safety

**Progress** · 21 of 29 roadmap items are complete. The three new items cover the queue and manifest features, isolated replacement validation and the [Explorer extension investigation](explorer.md). Automatic Explorer routing remains opt-in. No shell extension was registered. Protection and quarantine were left alone.

**Queue** · The queue snapshots source paths, destination, worker setting, algorithm and conflict policy. It runs verified copies in sequence. A stop, skip, failure or open dialog holds the remaining items. Earlier progress messages cannot update a later transfer. Waiting entries are session-only. Exiting with entries pending asks for confirmation. Moves and automatic replacement of older files require separate review. The report belongs to the current transfer, so hold the queue to export an intermediate report.

**Lists** · The importer matches relative names to a scan of the selected folder. It never uses a supplied filename as a path to open. The tests covered a SHA-256 reference value, UTF-8 names, a BOM, empty files, text and binary separators, malformed input, traversal, missing or mismatched data, duplicate names and refused overwrite. Export writes a fresh staging file and flushes it before publication. See [list format and limitations](../README.md#portable-checksum-lists).

**Replacement** · The previous review used size and modification time alone. Explicit replacement now requires the same file and volume IDs too. Older jobs without a usable identity can fail closed. A saved replacement decision is loaded from the journal on Resume. It cannot silently become the default for the next transfer. Replacement requires verification, including the Replace older option.

**Isolated trials** · Eight copy-only tests ran in debug and optimized builds. The tests exercised real renames within new fixture directories and checked source, published copy, retained previous version and journal recheck. They included a same-size substitution with the original timestamp, a writer holding the destination open, missing backup, interruption between renames, unverified replacement, disk full at flush and disconnection during publication with or without a successful rollback. A separate Python SHA-256 and filename comparison passed on 31 files in the nine latest debug fixtures, including partials. Disk-full and disconnection are injected error paths. Live cuts, physical disconnect, actual disk exhaustion and the post-reboot audit remain outstanding.

**Desktop and builds** · 39 selected Rust tests passed in debug, plus 12 focused release tests, simulated window checks, formatting, Clippy with warnings denied and Windows debug and release builds. The main test suite excluded live transfer cases and the previously flagged test binary. Hidden preview placement and close-button handling passed on both monitors at 144 DPI and in a 96 DPI virtualized context. The foreground window and clipboard sequence were unchanged. Windows returned [QUNS_BUSY](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ne-shellapi-query_user_notification_state) for the separate visible preview. The visible minimized-window test remains open. The benchmark helper's read-only `--storage` check classified all three mounted drive letters as NVMe. No HDD, removable or SMB results were inferred.

## 20 December 2026 · Pause and stop

**Transfer controls** · In `1ce9845`, paused workers wait for a signal. Stop wakes all of them and stays final even if Resume arrives late. A cancellation during conflict review prevents a late answer from starting a new journal. The window excludes paused time from its average speed and keeps “Stopping…” visible while the engine returns. Current I/O can still finish before a worker reaches the next checkpoint.

**Tests** · Two 64 MiB synthetic copies exercised pause during writing and pause during read-back. The first resumed and matched the original byte for byte. The second stopped with the original intact, a pending journal and an unpublished partial file. Separate tests covered eight waiting threads and a delayed Keep both choice. In one optimized run, the first worker paused after 0.48 ms during copying and 3.96 ms during read-back. Stop during paused read-back returned in 5.39 ms. These observations measure the engine on one NVMe volume. Windows UI latency, blocked I/O and other drive types remain unmeasured.

**Validation** · 27 selected Rust tests passed in debug. The four new control tests also passed in release. The Windows debug build, release benchmark helper, formatting, all-target Clippy and simulated window checks passed. The [three-round timing study](benchmark.md#verified-copy-phases) rechecked 4,323 outputs after the initial comparisons. The full suite and live cut and replacement paths remain untested in this pass.

**Endpoint protection** · Leave Bitdefender and quarantine unchanged. Revisit the earlier incident if it recurs. The cause remains unknown. No exclusions were added and no items were restored. Keep the missing-file case open in the release review.

## 20 December 2026 · Comparison and interrupted moves

**Decision** · Keep the four-worker automatic NVMe setting. In multi-file transfers with more than one worker, hash files below 32 MiB on their existing workers. This reduced CPU time and memory in all ten paired trials. Elapsed-time wins were evenly split. See the [chart](compare.html), [trial tables and limitations](benchmark.md) and [paired measurements](mixed-pairs.jsonl).

**Integrity** · The 75 comparison trials, 36 worker trials and 20 paired trials produced 49,465 files totaling 42.86 GiB. Every output passed an immediate comparison and a separate check against regenerated bytes. These results apply to primary data streams in fresh destinations during one Windows session. Post-restart verification is still outstanding.

**Recovery** · Previously a published file without a completion record was skipped after a length check. An interrupted move now carries a durable record of both paths and the verified checksums before the source rename. Resume leaves ambiguous jobs open. When all required copies match and the original path is absent, it completes the journal without moving any file. Verified numbered copies store their actual name and digest together. Older clients may reject new records.

**Validation** · The debug build, release benchmark helper, 23 selected Rust tests, all-target Clippy, formatting, simulated window controls and all nine comparison chart views passed. The interrupted-move tests construct the expected crash states with synthetic files. The original endpoint protection incident remains unresolved. No live moves, replacements, distribution or changes to security settings were performed. Windows continued to suppress the visible reminder while busy.

## 20 December 2026 · Morning validation

**Release status** · The prior quarantine remains unexplained. Distribution, live automatic cuts and live replacements are on hold. No antivirus exclusions, startup changes, clipboard replacement or new Explorer registration were used in this session.

- **Recovery** checks completed items with saved digests before unfinished workers start. A test added a named stream to one completed copy and confirmed that Resume refused to write the second file or change the journal. New verified replacements save the previous file's digest and named stream digests before renaming it. The synthetic backup test detected a changed stream independently of the incoming file.
- **Explorer** checks the requested file list, folder, operation and verification policy against the accepted paste. It rechecks the clipboard sequence and Explorer location at transfer start and after conflict review. The simulated UI covers automatic copy, cut, all four conflict actions and stale selections.
- **Reminders** gained a labelled Preview button that leaves the schedule intact. Hidden native windows measured 534 × 114 pixels on each of two 144 DPI monitors with 24 pixels of clearance from the working area's lower and right edges. The clipboard sequence stayed unchanged. Windows reported busy during the visible test, so the on-screen fade, focus and minimized-window experience still need confirmation.
- **Performance** is recorded in the [automatic copy follow-up](benchmark.md#automatic-copy-follow-up). All 7,205 primary streams passed a delayed check against deterministic bytes. Repeat the audit after the next normal restart.
- **Build** passed the Windows debug build, formatting, Clippy across all targets with warnings denied, 17 selected Rust tests and the simulated window suite. A separate two-monitor layout test passed. The full transfer suite was not run.

## 20 December 2026 · 0.2 development build

**Decision** · Keep distribution and live cut or replacement testing on hold. Continue with read-only checks, simulated scenarios and disposable copy fixtures. The earlier antivirus incident is unresolved. The build environment was repaired using the matching official Rust package. Protection settings and quarantine were left intact.

### Recovery

Completed verified entries now store primary and named-stream digests in the local job journal. Recovery lists up to five recent jobs that have checksums. Recheck uses the actual destination name, including numbered copies, and independently checks retained move originals. The saved record remains unchanged. Older clients do not understand the new checksum record and may reject a new interrupted journal.

Before a move renames the source, Hikyaku opens the final destination name and compares its length and Windows file identity with the staged file handle. An unsuccessful check stops the job and leaves that source in place. This check cannot prevent later changes by other programs.

### Updates

Settings offers **Check now**, automatic daily checks and a separate reminder switch. Both switches default to on. Only public stable release metadata is queried. A strict numeric version comparison accepts a three-part version with an optional leading v. The browser always opens the project's fixed release page. No downloaded code runs.

An eligible clipboard change shows a non-activating reminder for six seconds on the active monitor. The listener is registered only when a reminder is due. It checks the file format without reading clipboard contents. It does not require the Explorer paste chooser. A cached result expires for reminder purposes after seven days. Closing the app ends checks and reminders. There is no login task.

### Validation record

| Check | Result |
| --- | --- |
| Windows debug build | Passed |
| Selected Rust tests | 15 passed across the engine, desktop host, recheck and interrupted-job recovery |
| Public GitHub API | Separate live test passed. No public stable release was available |
| Simulated desktop UI | Passed update states and controls, reminder preferences, recheck, paste choices, stale clipboard and recovery |
| Missing files | Simulated an absent destination and retained original. Both produced separate failures |
| Integrity | Same-size content mismatch and altered named stream detected. The recheck preserved the journal and test data |
| Live notifications and Explorer cut | Pending. No real user clipboard was used in this session |

The selected run excludes live replacement and move scenarios, forced process exit, hard-link substitution and deliberate staged or prefix corruption. It does not qualify the build for release. The [roadmap](../ROADMAP.md) tracks the remaining evidence.

## 19 December 2026 · Initial comparison and incident

The [single-volume comparison](benchmark.md) recorded 75 successful point-in-time SHA-256 audits across 36,025 outputs. The baseline predates automatic collision handling and the new journal records. Rerun before making speed claims about the current build.

After a separate disposable conflict test, endpoint protection identified the test executable and quarantined a retained source. Only the previous version was present in the affected folder on later inspection. The cause of the missing destination is unknown. A test passing at completion is insufficient evidence of later availability.

Keep raw incident paths, screenshots and toolchain diagnostics outside public notes. For future entries, record the build, decision, evidence, limitations and next verification step.
