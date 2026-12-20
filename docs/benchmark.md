# Windows copy benchmark · Hikyaku 0.2 preview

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

## Reproduce

Run from the repository root on Windows with the Rust build prerequisites, Python 3.11+ and TeraCopy installed in Program Files. Close existing TeraCopy operations first. Allow at least 40 GiB of free space. The harness retains all files under a fresh local folder. It does not change your normal TeraCopy profile. Check the portable profile layout and history schema before using a different TeraCopy version.

```powershell
cargo build --release --locked --example bench
python tools/compare.py --rounds 5
```

For a separate file-worker sweep use `python tools/compare.py --tune --rounds 1`. The optional `--automatic` mode measures Hikyaku alone with conflict review enabled on empty destinations. The tuning sweep is separate from the tables. Use five rounds with `--automatic` to reproduce the follow-up.

To check a retained dataset without starting a transfer program, run `python tools/compare.py --audit-only local/bench-XXXXXXXXXXXXXXXXXXX --automatic --rounds 5` from the project directory. Substitute the actual run folder. Omit `--automatic` for the five-engine comparison. Use the original round count. The check derives the expected file set and contents independently of the saved timing log.
