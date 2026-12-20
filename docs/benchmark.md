# Windows copy benchmark · Hikyaku 0.2 preview

## Current comparison with conflict review

[Interactive chart](compare.html) · [All 75 trials](review.jsonl) · [Method and limits](#method-and-limits)

On 20 December 2026, Hikyaku at commit `97c793b` completed five runs per workload and mode with automatic conflict review enabled. These are release engine timings on one Windows 11 NVMe volume with 32 logical processors, Windows Explorer 10.0.26100.10248 and TeraCopy 4.0.0.11. Destinations were empty. This measures the scan for conflicts, without a dialog, replacement or move. The later interrupted-move fix and [hash scheduling experiment](#hash-scheduling-experiment) were developed after this comparison.

| Median seconds | Hikyaku copy | Windows Shell | TeraCopy copy | Hikyaku verified | TeraCopy verified |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1,200 small files | **0.839** | 5.281 | 1.974 | **2.007** | 2.539 |
| 240 mixed files | **0.527** | 1.420 | 0.567 | 1.104 | **0.883** |
| One 1 GiB file | **0.300** | 0.434 | 0.492 | **1.009** | 1.595 |

BLAKE3 verification includes destination read-back. Hikyaku took 21% less time at the median on the small files and 36.7% less on the large file. TeraCopy led on the mixed set. Hikyaku took 25% longer there, and individual Hikyaku runs ranged from 0.761 to 1.577 seconds. On that set, Hikyaku won two of five paired rounds with verification and three of five without. The 40 ms copy-only lead is small relative to the variation.

| Median verified cost | Hikyaku CPU seconds | TeraCopy CPU seconds | Hikyaku peak MiB | TeraCopy peak MiB |
| --- | ---: | ---: | ---: | ---: |
| Small | 2.516 | 2.625 | 9.3 | 53.8 |
| Mixed | 1.797 | 1.031 | 13.3 | 52.2 |
| Large | 2.938 | 1.656 | 33.5 | 51.9 |

CPU seconds are the sum of kernel and user time across all threads of the measured process. Peak MiB is the process's peak working set. The harness reads both from the Windows process handle after exit. The Hikyaku and Windows Shell helpers exclude their desktop interfaces. The TeraCopy profile runs the full program. Other processes, external audits and system cache consumption are excluded from these resource measurements. Launch-to-exit timing is shown separately in the interactive chart.

All 36,025 outputs passed byte-length, primary-stream SHA-256 and directory checks immediately after copying. A second read-only pass checked all 75 output trees and the sources against SHA-256 from a regenerated fixture stream. The drive and caches were shared with normal Windows activity. The comparison establishes neither performance on other systems nor a guarantee of persistence after restart.

### Reproduce the current comparison

Use the [prerequisites](#reproduce) below and a fresh output directory. Run these commands in the repository root. Replace the placeholder with the run folder printed by the harness.

```powershell
cargo build --release --locked --example bench
python tools/compare.py --review --rounds 5
python tools/compare.py --audit-only local/bench-XXXXXXXXXXXXXXXXXXX --rounds 5
python tools/report.py local/bench-XXXXXXXXXXXXXXXXXXX/results.jsonl local/my-comparison.html
```

The report validates trial counts and modes, then writes a new standalone file. Its copy + SHA-256 view adds each trial's independent audit time before calculating the median. The release helper SHA-256 for this run was `4C6645C5FE207B090C0E5BF7C2084B624AA4A11E5FF91072B7EADA950CD69748`.

## Mixed-workload worker sweep

[36 rotation trials](mixed-workers.jsonl) used the same 240-file fixture, BLAKE3 verification, file flushes, conflict review and the original release helper. The six rounds place each worker count in every position once. All 8,640 outputs passed immediate verification and a separate regenerated-data audit.

| File workers | Median seconds | Median CPU seconds | Peak working set, median MiB |
| ---: | ---: | ---: | ---: |
| 1 | 1.938 | 1.023 | 8.7 |
| 2 | 1.161 | 2.320 | 11.2 |
| 4 | **1.069** | 2.078 | 13.4 |
| 8 | 1.207 | 2.086 | 17.7 |
| 16 | 1.373 | 1.984 | 26.3 |
| 32 | 1.690 | 1.000 | 41.9 |

Four workers had the best median and led three rounds. Two workers led twice and eight led once. The automatic verified NVMe setting stays at four on this evidence. Manual worker selection is still available. To reproduce the sweep, use `python tools/compare.py --mixed-workers --rounds 6`.

## Hash scheduling experiment

The [ten paired trials](mixed-pairs.jsonl) alternated which build ran first. Both used four file workers, BLAKE3 verification, conflict review, the same flushes and a fresh mixed-file destination. The candidate hashes files smaller than 32 MiB on their file worker when several workers are already running. Large files and single-worker automatic jobs keep the existing parallel path.

| Median per mixed transfer | Prior build | Candidate | Candidate lower in |
| --- | ---: | ---: | ---: |
| Operation time | 1.059 s | 0.987 s | 5 of 10 pairs |
| Process CPU time | 2.047 s | 0.906 s | 10 of 10 pairs |
| Peak working set | 13.37 MiB | 11.93 MiB | 10 of 10 pairs |

Median CPU time fell by 55.7% and median peak working set fell by 10.8%. The two builds split the elapsed-time wins equally. We kept the change for its CPU and memory savings. This test cannot establish a consistent speed improvement or a new ranking against TeraCopy. All 4,800 outputs passed the immediate and regenerated-data audits.

The baseline was the same helper used in the three-way comparison. The candidate helper SHA-256 was `9EE852C248AC7F40A06FDDEC76F5DE001FE10ECF1D87E416C1FA1F28A0675531`. The candidate also included recovery changes outside the exercised empty-destination path. To repeat, preserve a trusted earlier helper in a separate directory, build the candidate and run `python tools/compare.py --baseline local/baseline-97c793b/bench.exe --rounds 10`. Add `--audit-only` followed by the run folder to repeat the check without executing either helper.

## Verified copy phases

On 20 December 2026 the release benchmark helper at `1ce9845` ran three rounds of automatic BLAKE3 copies on the same NVMe volume. All 4,323 output files passed an immediate SHA-256 comparison and a second check against regenerated data. [Nine raw measurements](phases.jsonl) include process costs and launch-to-exit time.

| Workload | Operation seconds, median (range) | Setup s | Copy worker s | Flush worker s | Verify worker s |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1,200 small files | 2.566 (2.496–2.949) | 0.108 | 0.172 | 4.195 | 0.063 |
| 240 mixed files | 1.123 (1.071–1.699) | 0.031 | 0.207 | 1.671 | 0.459 |
| One 1 GiB file | 1.036 (0.909–1.224) | 0.003 | 0.388 | 0.354 | 0.276 |

Each phase shows its own median. Setup measures elapsed time through planning, collision review and journal creation. The last three columns sum time spent by file workers in each run. Four workers overlap on the small and mixed workloads, so worker seconds can exceed operation time. The single large file used one file worker. Copy includes source hashing, flush measures staged data sync calls, and verify includes seeking back and comparing hashes. These counters cover primary and named streams. Per-file opens, publication, metadata and later journal writes fall outside those three counters.

Flush waits dominated measured worker time on both multi-file sets. Test how many concurrent writes the device handles well while keeping every flush and read-back. Three rounds on one machine cannot establish a general speed advantage. This follow-up measures Hikyaku alone. The earlier three-way comparison remains separate.

To repeat, build the release example as above and run `python tools/compare.py --automatic --rounds 3`. Repeat with `--audit-only local/bench-<run-number>` for the independent check. Phase timing is disabled in the desktop app.

## Earlier baseline

**Historical results · distribution on hold.** These 75 runs used fresh destinations with Skip existing. They preceded the final automatic cut and conflict-dialog changes. The follow-up test of the automatic collision scan could not start because the Rust toolchain's Cargo executable was missing. Cargo has since been repaired. The [automatic copy follow-up](#automatic-copy-follow-up) measures the updated journal on Hikyaku alone. A separate conflict test later had a recovery file quarantined and the corresponding new destination was no longer present. Do not use this preview for important files.

The test used one local NVMe volume, Windows 11 with Explorer 10.0.26100.10248, 32 available logical processors, and the installed TeraCopy executable with file version 4.0.0.11. The results cover this PC under normal caching. No other drive or network share was tested.

All **75 transfers** passed an independent audit of the output tree, file sizes and SHA-256 digests. Across 36,025 output files the test copied 30.67 GiB. That audit covers the primary data stream. Separate functional tests exercise named streams and timestamps.

## Median operation time in seconds

Each cell is the median of five runs. Lower is faster. The first three columns measure copy without destination verification. The last two include BLAKE3 verification.

| Workload | Hikyaku copy | Windows Shell | TeraCopy copy | Hikyaku verified | TeraCopy verified |
|---|---:|---:|---:|---:|---:|
| 1,200 files × 8 KiB | **0.793** | 5.299 | 1.966 | **2.442** | 2.625 |
| 240 mixed files, 222.83 MiB | **0.363** | 1.181 | 0.539 | **0.942** | 0.967 |
| One 1 GiB file | **0.264** | 0.344 | 0.391 | **0.950** | 1.379 |

The 1 GiB verified transfer took 31% less time than TeraCopy on the median run. Hikyaku verified it at 1,078 MiB/s versus 743 MiB/s for TeraCopy. Verified mixed files differed by only 25 milliseconds at the median. That is smaller than the run-to-run variation. Both verified applications won individual runs on the small and mixed sets.

For small files, verifying every staged file can cost more time than the copy itself. The fastest copy-only measurements do not include a flush and read-back guarantee. Leave BLAKE3 enabled when integrity matters.

## How variable were the results?

| Workload | Hikyaku verified range | TeraCopy verified range |
|---|---:|---:|
| Small | 2.098–2.956 s | 2.537–2.721 s |
| Mixed | 0.623–1.350 s | 0.868–1.367 s |
| Large | 0.842–1.017 s | 1.302–2.019 s |

## The same independent verification on all three

Explorer has no comparable built-in BLAKE3 phase in this test. For a common baseline the following table adds the same independent Python SHA-256 read-back of each destination to each copy-only run, then takes the median. All three use the same precomputed source manifest. This audit detects differing bytes after publication. Hikyaku's default verification runs before publication.

| Workload | Hikyaku + audit | Windows Shell + audit | TeraCopy + audit |
|---|---:|---:|---:|
| Small | 1.238 s | 5.721 s | 2.514 s |
| Mixed | 0.785 s | 1.604 s | 0.957 s |
| Large | 1.777 s | 1.839 s | 1.878 s |

## Method and limits

- [Raw timings](benchmark.jsonl) record seconds, launch-to-exit wall time, separate SHA-256 audit time, workload, payload, file count and trial. Hikyaku entries also record file worker count. Storage code 5 means NVMe.
- [The harness](../tools/compare.py) generates deterministic pseudorandom content. Small and mixed sets use 16 subfolders. The mixed workload repeats 512 B, 8 KiB, 64 KiB, 512 KiB, 1 MiB and 4 MiB forty times. Each run has a fresh empty destination. The order rotates by one position each round. Sources are checked again at the end.
- [Hikyaku](../examples/bench.rs) times the release engine including planning, recovery records and completion. Automatic tuning chose 4 file workers for small and mixed verified jobs and 32 for those copy-only jobs. One file uses one file worker with a pipelined reader and parallel BLAKE3 when enabled.
- [Windows Shell](../native/bench.cpp) uses Microsoft's [IFileOperation](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nn-shobjidl_core-ifileoperation) CopyItem and PerformOperations with dialog suppression. Timing includes COM setup and completion. This is a Shell engine measurement. It excludes manual gestures and the visible Explorer UI.
- [TeraCopy](https://support.codesector.com/en/articles/8789945-teracopy-command-line) uses two isolated portable profiles, two configured threads, ten 1 MiB buffers, xxHash3-64 for the ordinary copy profile and BLAKE3 for the verified profile. The harness checks the phase list and matching source and target hashes in TeraCopy's own history. Timing uses the first recorded copy start through the last recorded finish. TeraCopy may exclude preparatory work from this interval. Using its recorded times avoids charging it for application launch and exit.
- The timers differ by implementation. Wall times include a console helper for Hikyaku and Windows Shell and the full TeraCopy process for TeraCopy. No GUI startup ranking is implied.
- The source manifest warms the cache. No cache purge, exclusive machine control, durability test, power cut or statistical significance test was performed. These results cannot predict sustained speed beyond RAM or behavior on other media.

## Automatic copy follow-up

On 20 December 2026 the updated Hikyaku engine ran five trials per workload with automatic conflict detection, BLAKE3 and the checksum journal. Each destination was empty. This measures the engine from planning through completion. No clipboard shortcut, real conflict prompt, move or replacement was involved. The previous Windows Shell and TeraCopy runs were on a different occasion, so these times cannot establish a new head-to-head ranking.

| Workload | Median seconds | Range in seconds |
| --- | ---: | ---: |
| 1,200 files × 8 KiB | 2.400 | 2.114–2.837 |
| 240 mixed files | 0.977 | 0.724–1.322 |
| One 1 GiB file | 0.802 | 0.783–1.535 |

The [15 timing records](automatic.jsonl) cover 7,205 outputs and 6.13 GiB. All passed SHA-256 comparison after copying and again after the run. A further read-only pass checked the source and each output tree against bytes regenerated from the fixture seed. This covers paths, sizes and primary streams. The checks ran during the same Windows session. Verification after a restart remains open.

## Small device trial

This separate warm-cache responsiveness test uses 32 files totaling 12.53125 MiB. Each of three rotations runs automatic scheduling, one, two and four workers in a shifted order. The Rust helper times planning through completion, including the job journal, flush and BLAKE3 read-back. Python checks names, byte counts and SHA-256 against deterministic input outside that interval. The helper SHA-256 was `619b1a16e649e4cba5e0a365b699839ca1f10b14a1eaeae68e36cef24d893a44`. See the [15 raw measurements](device-nvme.jsonl).

| Same-volume NVMe | Median ms | Range ms |
| --- | ---: | ---: |
| Automatic (selected four) | 226.6 | 168.2–233.3 |
| One worker | 271.4 | 261.2–311.0 |
| Two workers | 204.3 | 149.7–220.8 |
| Four workers | 171.0 | 169.1–191.9 |
| Pause to worker parked | 0.63 | 0.62–0.75 |
| Resume to next write counter change | 0.80 | 0.77–0.81 |
| Stop to worker return | 5.61 | 4.37–5.65 |

All 384 files passed independent verification. Each rotation also interrupted one 32 MiB single-worker copy. The counter remained stable for 120 ms during Pause. After Resume and Stop, each 4 MiB partial matched its source prefix and no final name existed. These are engine timings under concurrent desktop load. The automatic and explicit four-worker runs show how much timings can vary. Leave scheduling unchanged pending more evidence.

### Removable NTFS

On 20 December 2026, the same trial ran from NVMe to a 16 GB USB flash drive. The first attempt stopped before any transfers when Windows denied drive-name translation. After [validating normalized paths through open handles](notes.md#20-december-2026--removable-drive-validation), the retry used the same empty folder. The [15 raw measurements](device-usb.jsonl) used helper SHA-256 `2a030fc5458ebb73842a4701e52fff827bd3bd87421bbc87b0f2f4c753294a11`.

| Verified copy | Median seconds | Range seconds | Median MiB/s |
| --- | ---: | ---: | ---: |
| Automatic (selected two) | 2.545 | 2.428–3.789 | 4.92 |
| One worker | 3.244 | 2.984–3.637 | 3.86 |
| Two workers | 3.173 | 2.600–3.715 | 3.95 |
| Four workers | 2.241 | 2.028–3.928 | 5.59 |

| Single-worker interruption | Median ms | Range ms |
| --- | ---: | ---: |
| Pause to worker parked | 63.1 | 56.9–206.9 |
| Resume to next write counter change | 139.5 | 57.4–230.4 |
| Stop to worker return | 67.0 | 62.7–74.0 |

All 384 copies matched regenerated SHA-256 data. Recheck verified all 384 distinct destinations against their BLAKE3 records. The three stopped trials left 4 MiB each, all matching their source prefixes with no final name. The 162.375 MiB retained payload includes those partials. All checks ran in the same Windows session. Physical disconnect and post-restart persistence remain open.

The final read-only audit used helper SHA-256 `2cd3861bea12d795826fb73cc366c8ee466c1e5382e2a3a014d2bf95670f75aa`. That build added the journal audit and explicitly compared the original path spelling with the verbatim path. The timed writes preceded this last refinement.

Four workers had both the fastest median and the slowest single run. Automatic and explicit two-worker runs used identical concurrency and still differed. With three samples each and overlapping ranges, leave automatic scheduling unchanged. This Hikyaku-only USB workload cannot establish a speed advantage over Explorer or TeraCopy.

### Repeating the small trial

Build with `cargo build --release --locked --example device` and run `python -B tools/device_trial.py <existing-destination>`. Allow 512 MiB free. The harness retains sources and results in a new local trial folder and writes outputs below a matching new destination folder. Add `--audit <trial-name>` to recheck without writing. After a preflight error, `--retry-empty <trial-name>` requires an empty destination and matching generated inputs. It creates a separate log.

Run `target\release\examples\device.exe <absolute-trial-folder> --check` to check path resolution only. Use `--recheck` after all 15 trials to verify completed records, distinct paths and pending jobs. Use the matching local fixture directory and adjust the executable location if using a custom Cargo target directory.

## Reproduce

Run from the repository root on Windows with the Rust build prerequisites, Python 3.11+ and TeraCopy installed in Program Files. Close existing TeraCopy operations first. Allow at least 40 GiB of free space. The harness retains all files under a fresh local folder. It does not change your normal TeraCopy profile. Check the portable profile layout and history schema before using a different TeraCopy version.

```powershell
cargo build --release --locked --example bench
python tools/compare.py --rounds 5
```

For a separate file-worker sweep use `python tools/compare.py --tune --rounds 1`. The optional `--automatic` mode measures Hikyaku alone with conflict review enabled on empty destinations. The tuning sweep is separate from the tables. Use five rounds with `--automatic` to reproduce the follow-up.

To check a retained dataset without starting a transfer program, run `python tools/compare.py --audit-only local/bench-XXXXXXXXXXXXXXXXXXX --automatic --rounds 5` from the project directory. Substitute the actual run folder. Omit `--automatic` for the five-engine comparison. Use the original round count. The check derives the expected file set and contents independently of the saved timing log.
