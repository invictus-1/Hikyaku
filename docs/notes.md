# Hikyaku engineering notes

[Roadmap](../ROADMAP.md) · [File safety](safety.md) · [Benchmark report](benchmark.md)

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
