# Hikyaku roadmap

**Updated 20 December 2026 · 0.2 preview · Distribution on hold**

The next milestone is a repeatable, independently verified transfer after Windows restarts. Use disposable files until the safety investigation is resolved.

[Engineering notes](docs/notes.md) · [Safety and recovery](docs/safety.md) · [Benchmark evidence](docs/benchmark.md)

## 1. Protect both versions of a file · In progress

- [x] Stage copies, flush verified data and compare checksums before publication.
- [x] Ask about collisions before starting an automatic paste. Support Skip, Keep both, Replace with backup and Cancel.
- [x] Keep a recovery copy for moves. Check that the destination name still resolves to the staged file before renaming the source.
- [x] Save per-file and named-stream checksums. Offer read-only rechecks for recent completed transfers.
- [ ] Resolve the endpoint protection incident. Record vendor findings and test the affected scenario in isolation with protection enabled.
- [x] Block Resume before writing if an entry with a saved checksum has changed. Test with a modified named stream.
- [x] Record and recheck previous versions independently of incoming files. Exercise the journal with synthetic backups.
- [ ] Validate the entire replacement path in isolation, including interrupted publication, missing backups, drive removal, low space and concurrent writes.

**Exit criteria** · For every trial, compare the independent source manifest with each destination, retained original and expected backup immediately, after scanning and after reboot. Document any discrepancy. An unexplained missing or changed file blocks a release.

## 2. Explorer and background use · In progress

- [x] Keep Ctrl+V integration opt-in with chooser, automatic routing and Explorer fallback.
- [x] Add manual checks and optional daily GitHub checks while Hikyaku is open or minimized.
- [x] Implement a small bottom-right update notice after a file copy or cut. Limit reminders to once per day.
- [x] Verify hidden reminder geometry on both 150% monitors and suppression while Windows reports busy.
- [ ] Verify visible dismissal and focus with the window minimized, at other scaling levels and with reminders disabled.
- [x] Revalidate the original Explorer action and file selection at transfer start and the clipboard and folder after conflict review.
- [ ] Validate live automatic Ctrl+C and Ctrl+X followed by paste, including stale selections, Explorer tabs, desktop destinations, conflicting names and cancellation.
- [ ] Investigate a supported on-demand Explorer extension for context menus and drag-and-drop. Document the exact Windows operations it can handle and preserve a direct Explorer fallback.

**Exit criteria** · No duplicate transfers, lost cut selections or unexpected replacements. Closing Hikyaku ends reminders and shortcut handling. No login entry or resident service is planned.

## 3. Measure performance on the current build · Planned

- [x] Establish a 75-run single-volume NVMe baseline against Windows Shell and TeraCopy.
- [x] Run 15 automatic Hikyaku copy trials with the checksum journal and add a read-only SHA-256 audit against regenerated fixture data.
- [ ] Repeat with the new journal records and automatic conflict review. Measure verification, setup latency, CPU, peak memory and throughput separately.
- [ ] Extend the same workload to a second drive, HDD, removable storage and SMB. Separate warm and cold cache observations.
- [ ] Compare automatic worker selection with manual sweeps. Measure responsiveness while pausing and canceling large jobs.

**Exit criteria** · Publish medians, ranges, build identifiers and independent checksums. Label inconclusive results and slower cases. Compare equivalent verification settings.

## 4. Release readiness · Planned

- [ ] Test clean install, upgrades, older journals, screen readers, keyboard navigation and all three themes at high DPI.
- [ ] Add checksum manifest import and export, queue controls and clearer recovery instructions.
- [ ] Review dependencies and distribution licensing, sign the Windows build, publish independent SHA-256 checksums and document rollback.
- [ ] Test the update reminder against a real stable release from an older build. Keep installation user-initiated.

**Exit criteria** · All safety blockers are closed. Each supported feature has passing evidence in the [notes](docs/notes.md), with remaining limitations in the release notes.
