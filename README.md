![Hikyaku 飛脚 — Verified file transfers for Windows](docs/banner.png)

# 飛脚 Hikyaku

**Hikyaku copies and moves files on 64-bit Windows 10 and 11, and proves that every copy is right.** It works on many files at once and reads each copy back from the drive itself, not from Windows' memory. One block that doesn't match is written again. If it still doesn't match, you are told, and your original stays.

*Hikyaku* (飛脚) means *flying feet*, the couriers who ran letters across old Japan. It is part of the free 生活 (Seikatsu) Suite.

![The window in the Pine theme](docs/window.png)

## Copy, move, test

1. Drop files or folders into the window, or paste them with Ctrl + V.
2. Choose where they go. If something is already there, you decide before anything is written: skip it, keep both, or replace it. Replaced files aren't deleted: they go into a folder **Replaced files** with the date, under their own names.
3. Press Start. You can pause or stop at any time.

**Move** on the same drive is only a new name and takes a moment, unless you want the originals to stay: then it copies and checks as well. To another drive, Hikyaku copies and checks everything first. Only then the originals go to the Recycle Bin. You can also have them deleted or left where they are.

**Test** reads files and shows their checksums, or checks them against a list (`.sha256`, `.sha512`, `.b3`, `.md5`).

What can't be copied is named in the file report, and everything else goes on. **Try the failed again** takes only those.

## If something goes wrong

The PC loses power, the USB stick is pulled out, the drive is full: files that are finished are complete, and nothing carries its final name before it is proven. Open **Recovery** and choose **Resume**. Hikyaku checks what is there and goes on with the rest, also in the middle of a large file. **Recheck** reads finished copies again, weeks later if you like. How this works, and how it was tested, is in [File safety](docs/safety.md).

## Speed

Every kind of drive gets its own way of working: many files at once on an SSD, one after the other on a hard disk. [How it compares with TeraCopy, Explorer and robocopy](docs/benchmark.md), checks included.

A drive that freezes when too much comes at once, as some USB cases do, gets fewer files at a time until it answers well again. The window says so, and it says when it is only waiting for the drive.

## More

- **57 checksums**, BLAKE3 unless you choose another one. BLAKE3 or SHA-256 suit nearly everybody. Old ones such as MD5 are there to compare with old lists.
- **A queue** for verified copies, one after the other. Start Hikyaku a second time for two transfers at once.
- **Hikyaku in Explorer**, if you switch it on in the setup or in the settings: paste files as always, and a question comes: Windows or Hikyaku? With a tick for "always do it this way". The right-click menu gets "Copy with Hikyaku to…", "Move with Hikyaku to…" and "Paste with Hikyaku" (in Windows 11 under "Show more options"). Hikyaku doesn't have to be open for it. On a PC where the user account control of Windows is switched off altogether, Explorer leaves such additions of one person aside, and Windows copies as always. Dragging, the desktop, network places and moves within one drive stay with Windows. It is off by default. What Explorer asked and what was done is kept in `%LOCALAPPDATA%\Hikyaku\Explorer.log`, in fixed words and numbers and without a single name of a file. It stays on your PC, never grows beyond 64 KB and goes with Hikyaku.
- **Without installing**, the portable Hikyaku can take over Explorer's Ctrl + V while it is open, also only if you switch it on. That adds nothing to Windows.
- **Seven themes**, from Pine to Sumi.
- **Seven languages**: English, German, Spanish, Russian, Chinese, Japanese and Korean. It starts in the language of Windows, and Settings has the choice.
- **Updates**: once a day Hikyaku asks GitHub for the newest version number, unless you switch that off. It downloads nothing by itself. Nothing else ever leaves your PC.

![The setup folding its crane](docs/setup.png)

## Installation

1. Download `Hikyaku-Setup-<version>.exe` from the [latest release](https://github.com/invictus-1/Hikyaku/releases/latest) and open it.
2. Choose a look, and whether you want it on the desktop. It installs for your Windows account only, without an administrator.

Hikyaku isn't signed with a paid certificate, so Windows may warn you the first time. Choose **More info**, then **Run anyway**.

To update, run a newer setup. To remove Hikyaku, use Windows' Installed apps. Your files are never touched by either.

**Without installing:** `Hikyaku-Portable-<version>.exe` is the same program. You can also [build it yourself](#build).

Windows needs the Microsoft Edge WebView2 Runtime to draw the window. Windows 11 has it.

## Build

Install Rust for `x86_64-pc-windows-msvc`, the Visual Studio C++ Build Tools with the Windows SDK, and Python 3.11 or newer. Then, in PowerShell 7:

```powershell
cargo fetch --locked
pwsh tools/build.ps1
```

`dist` then holds the setup and the portable program: the same file under two names.

```powershell
cargo test --locked
```

runs the tests that only write below `local\tests`. Those that move, replace or recycle files are left out unless you ask for them. Run them on a test PC: set `HIKYAKU_TESTS` to an empty folder and `HIKYAKU_OTHER` to one on a second drive, then `cargo test --locked --lib -- --ignored`.

## Licence

Hikyaku is free software under the [GNU General Public License, version 3 only](LICENSE), with [additional terms](ADDITIONAL-TERMS.md): you may use, study, change and share it, but not pass it off as your own. It comes without any warranty. The parts of others keep [their own licences](licenses/THIRD-PARTY.txt), which you also find in the settings.

Found a way it could lose or damage a file, or do something it shouldn't? Please read [Security](SECURITY.md).
