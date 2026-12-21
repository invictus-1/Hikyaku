# Final validation pass

**In progress.** See the [recorded checks and open issues](notes.md#21-december-2026--final-validation) and [two-drive timings](benchmark.md#two-nvme-drives). No script on this page schedules itself or changes startup settings. Begin each session by recording the Git revision, Windows build, drive type, cache condition and tool versions. Keep detailed paths, journals and antivirus events private. Put only reviewed, anonymized results in [engineering notes](notes.md).

## 1. Establish the safety baseline

Use isolated, disposable inputs with separately retained reference copies. Keep endpoint protection and quarantine unchanged. Do not run an unrestricted Cargo test suite on a working desktop. The historical choices test was associated with an endpoint alert. Separate file-only checks from live shell actions.

| Evidence point | Record |
| --- | --- |
| Before an operation | Source and existing destination names, lengths, SHA-256, alternate streams and reference copies |
| Immediately afterward | Original, final and expected retained paths, partials, logs, saved checksums and discrepancies |
| After normal endpoint processing | Same inventory, signed detection details if available, affected process, timestamp and event identifier |
| After the next normal restart | Repeat read-only comparisons with the same reference data. Reconnect only the original test device. |

If a file is missing or altered, stop the affected batch. Leave all versions, partials, security settings and quarantined items untouched. Save the file report and event details, use **Inspect** or **Recheck** as appropriate and compare against the independent references. A later clean run does not resolve an earlier unexplained loss. Keep live moves and public distribution on hold while that safety blocker remains.

## 2. Build and isolated checks

Use one build job and one test thread on a busy machine. The test thread setting does not limit production transfer workers. Review test selection before starting. Keep local fixtures and results.

~~~powershell
$env:CARGO_BUILD_JOBS = "1"
cargo fmt --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --release --lib --test legacy --test recheck --test manifest --test recovery --bin Hikyaku-Windows -- --test-threads=1
node tests/window.cjs
node tests/report.cjs
python -B tests/benchmark.py
python -B tests/accessibility.py
cargo test --locked --offline --release --bin Hikyaku-Windows window_tests::hidden_webview -- --ignored --exact --nocapture
~~~

Use the existing jsdom and Playwright environments. Record each exit code and stop on the first failure. In particular, confirm an interrupted move with its original still present reports a missing planned recovery path, does not rename the source, and remains blocked for Resume. A saved backup alone should be readable through Inspect without restoring it. Verify that a same-length substituted file triggers the safety stop. Recheck jobs that were closed before the upgrade.

## 3. Local package and clean account

1. Review [SDK and dependency notices](distribution.md). Run `python -B tools/preview.py --check-notices` first. Investigate mismatches before packaging.
2. From a clean commit use `python -B tools/preview.py --previous <verified-previous-exe>` and `python -B tools/sources.py`. Compare both ZIPs with their independent SHA-256 sidecars, inspect the archive inventories and reproduce the build using the matching [source material](distribution.md#local-release-materials). Keep all archives private.
3. In a fresh Windows test account launch the older portable preview, leave Explorer off, choose Dusk, disable reminders and perform one verified disposable copy. Record the checksum and job identity. Close the app and preserve the older profile and jobs. Launch the new executable from another folder. Check the theme, both update switches and the old job through Recheck. Follow the [rollback procedure](preview.md#trial-and-rollback) without replaying new jobs in an older build.
4. On an available desktop, use Narrator, keyboard and all three themes. Check both window sizes, forced colors and 100%, 150% and 200% scaling where available. Verify that long paths can be read, Cancel is focused first, Shift+Tab and End reach the last conflict, and Escape cancels exactly once. Confirm Inspect and Resume announce distinct actions and routes. Record actual spoken results separately from UI Automation.

**Journal compatibility.** Build [upgrade_trial](../examples/upgrade_trial.rs) against each engine in separate build directories with `cargo build --release --locked --offline --example upgrade_trial`. Supply the same example to the older source tree if absent. From one working directory with an ordinary local NTFS folder named `local`, run the older helper with `seed`. Preserve the new fixture and its printed name. Record SHA-256 values for its eight files and read the four Zone.Identifier streams. Run each helper with `audit upgrade-<printed number>` in new, old, new order. Compare all bytes after each audit and confirm the locked input still has no destination. This exercises journal readers only. Complete the fresh account test separately.

**Spoken checks.** Start Narrator on a reserved desktop and minimize Narrator Home. Run `cargo test --locked --offline --release --bin Hikyaku-Windows window_tests::narrator_sample -- --ignored --exact --nocapture` for the conflict choices. For a separate Recovery sample, replace `window_tests::narrator_sample` with `window_tests::narrator_recovery`. Listen for Inspect, Resume, Recheck and the long path ending in finish.txt. Both visible samples cycle focus without activating the buttons. The log measures page focus only. Record missing or unclear speech separately. End Narrator after the test.

## 4. Live Explorer trial

Only on a reserved test desktop after the move safety hold is cleared. The [original two-tab protocol](explorer.md#repeat-with-disposable-data) covers stale destinations and stale clipboard selections. Run it separately. The following sequence uses a fresh set of files.

Run `python -B tools/explorer_trial.py --prepare-final`. Record the printed tag. The tool prepares two independent reference folders, an input folder and an output folder under local. It never sends shortcuts. Check each stage with `python -B tools/explorer_trial.py --audit-final TAG --through STAGE`. Substitute the actual tag and stage. Audit before proceeding to the next action. Use only the named files from **Hikyaku input**. Temporarily enable automatic routing for the trials, then turn it off.

| Stage | Manual action | Expected result |
| --- | --- | --- |
| ready | Audit before opening Explorer | 20 files, including both reference sets |
| cancel | Cut the file ending in -cancel.txt and paste in Hikyaku output. Cancel the conflict. | No file changes |
| skip | Cut -skip.txt and paste in output. Skip existing. | No file changes |
| cut | Cut -cut.txt and paste in output | One verified destination and one retained original |
| keep | Cut -keep.txt and paste in output. Keep both. | Existing file, numbered incoming copy and retained original |
| replace | Cut -replace.txt and paste in output. Replace and back up. | Incoming file, previous version and retained original |
| desktop | Copy -desktop.txt to the test account's desktop via Ctrl+V | Exactly one new tagged desktop file and all 23 fixture files |

For the desktop audit add `--desktop <absolute-test-desktop-folder>`. Only the tagged desktop file is hashed. The audit cannot establish focus, which engine ran, or clipboard behavior. Record these separately from the visible window and report. Confirm there was no duplicate Windows transfer, no unexpected replacement and no remaining shortcut interception after closing Hikyaku. Repeat the final read-only audit after endpoint processing and restart.

## 5. Storage matrix

Build `cargo build --release --locked --offline --example bench` and use [the storage procedure](benchmark.md#cross-volume-validation-plan). Keep removable, mechanical, second solid-state and SMB results distinct. Confirm the physical device and protocol independently. A second volume can share the same physical disk. Never extend a previous USB write allowance automatically.

After a normal restart, run `python -B tools/restart_audit.py --cross-drive ROOT` with the original second drive root, including its trailing backslash. The tool requires the retained trials matching both published cross-drive logs, the original volume and paired tickets. It checks all three sets without launching a transfer application. An explicit `--same-session` performs an ordinary reread. Neither mode measures first-read copy speed. Run any planned first-read measurements on separately prepared inputs before other disk-intensive checks.

## 6. Release and update delivery

Keep the last known preview, independent checksums and rollback notes. Finish the [distribution review](distribution.md) and resolve all missing-file discrepancies before considering release. Publishing, signing and tagging are separate actions. No test should create a public release.

When a genuine newer stable release exists, follow the [older-build reminder trial](notes.md#21-december-2026--update-preferences-across-windows). Confirm one notice after a file selection, no repeat after a second selection or restart within the day, no focus change and no automatic installation. A synthetic version cannot complete this milestone.
