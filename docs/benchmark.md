# Speed

Measured on 21 December 2026 on one Windows 11 PC, from one NVMe SSD to another, with the PC's antivirus on. Each number is the median of three runs, in seconds. The programs took turns, and every copy was compared with its original afterwards (SHA-256).

**With every copy checked:**

| | Hikyaku (BLAKE3) | TeraCopy |
| --- | ---: | ---: |
| 3,000 small files, 25 MB | **1.8** | 3.6 |
| 300 photos, 1.65 GB | **1.3** | 2.0 |
| One file of 4.3 GB | **4.7** | 7.9 |

**Without a check:**

| | Hikyaku, check off | TeraCopy | Explorer | robocopy /MT:32 |
| --- | ---: | ---: | ---: | ---: |
| 3,000 small files, 25 MB | 1.8 | 4.3 | 18.6 | **1.6** |
| 300 photos, 1.65 GB | **1.9** | **1.9** | 3.8 | 2.2 |
| One file of 4.3 GB | **4.7** | 5.0 | 4.8 | 6.1 |

## What the time means

It ends when everything is **on the drive**. Most programs say they are done while Windows still holds a part of the files in memory. If you pull the drive out then, that part is lost. Hikyaku waits for the drive by itself. For the others, the time until Windows had written everything was added. Without that addition they look faster: robocopy is "done" with the small files after 0.7 seconds and with the large one after 2.7.

## Careful with these numbers

- Three runs on one PC show a direction, not a law. Single runs of the same program differed by up to three times, because an SSD writes at different speeds as its fast part fills up.
- On a hard disk or a USB stick the drive decides, and all programs come close to each other.
- Small files are slow because Windows and the antivirus open, name and close each one. That's most of the time, in every program.

## Measure it yourself

```powershell
cargo build --release --example trial
python tools/compare.py D:\new-sources E:\new-copies 3 photos
```

Both folders must be new. `small`, `photos` and `large` choose the files, which are made up. TeraCopy is copied into a portable folder of its own, so your settings stay as they are.
