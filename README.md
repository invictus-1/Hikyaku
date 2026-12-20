![Hikyaku 飛脚 — Verified file transfers for Windows](docs/banner.png)

# 飛脚 Hikyaku

Hikyaku copies files in parallel and reads each copy back before giving it its final name. Drop in files and folders, choose a destination, and watch copy and verification progress in one window.

**Windows x64 · 0.1.0 preview** &nbsp; [Build](#build-on-windows) · [File safety](docs/safety.md) · [Checksums](#checksums) · [Performance](#performance)

This is an early preview. Start with disposable files and keep independent backups. There is no signed release yet.

## Using Hikyaku

1. Choose **Copy**, **Move** or **Test**. Drop files into the window, paste a file selection with Ctrl + V, or use the pickers.
2. Select an existing destination folder for a copy or move. The default policy skips existing files. **Keep both** numbers the new copy. **Replace older** retains a backup of each previous version.
3. Choose a checksum. BLAKE3 is the default. Test mode can also compare a single file with an expected digest.
4. Press Start. Pause or stop between chunks. Open **File report** to see hashes, retained paths and errors. Save a JSON report before starting another transfer.

**Move keeps a recovery copy.** Each source file is renamed in its original folder only after its copy has been verified and published. This leaves the original folders and uses space on both drives. Read [how recovery works](docs/safety.md) before using Move.

The three themes are Pine, Dusk and Snow. Choose one in Settings. Hikyaku remembers the theme for your Windows account.

## Explorer paste chooser

The experimental chooser is off by default. Enable it in Settings and leave Hikyaku open or minimized. When Explorer's file pane has focus and the clipboard contains files, Ctrl + V can offer Explorer, Hikyaku, or Hikyaku with replacement of older versions. Closing the application ends the integration.

This preview handles one transfer at a time. The shortcut is registered while eligible, so very fast focus changes or another clipboard utility can interfere. It does not replace right-click Paste, drag-and-drop between Explorer windows, or operations initiated by other apps. Use the standard Explorer menu for unsupported locations. Explorer integration still needs end-to-end testing across Windows builds, tabs and desktop configurations.

## Checksums

[57 selectable variants](src/hash.rs) cover BLAKE3, BLAKE2b / BLAKE2s, XXH3, XXH64, XXH32, CRC-32, CRC-32C, CRC-64, Adler-32, SHA-1, SHA-2, SHA-3, Keccak, RIPEMD, Streebog, Whirlpool, Tiger, Tiger 2, SM3, GOST94, MD2, MD4, MD5, Grindahl, Panama and RadioGatun.

Use BLAKE3 for routine verification or SHA-256 to compare a published SHA-256 checksum. Fast non-cryptographic and older hashes are for compatibility and accidental errors. Matching two hashes does not establish who supplied a file. **Off** is available for Copy only and skips read-back. Reports use JSON. Import of third-party checksum manifests is still planned.

## Performance

Rust workers process files in parallel, largest first. Automatic mode uses up to the available logical processors, with no fixed application ceiling on the worker setting. For a small number of large files, BLAKE3 can also use a shared Rayon pool. The worker setting controls file workers. Set it to 1 to disable parallel hashing as well.

More workers can slow a single disk down. Try 1–2 for a mechanical disk or a busy share, then measure on your own hardware. The live graph tracks bytes processed, including read-back. The final speed is payload bytes divided by elapsed time.

The [benchmark](tests/files.rs) creates a 256 MiB test file and checks the output byte for byte. It runs on the local filesystem with Windows caching. Results depend on storage, load, cache and verification. There is no claim of a speed advantage over other applications.

## Build on Windows

Install stable Rust for the x64 MSVC target, Visual Studio C++ Build Tools with the Windows SDK, and the Microsoft Edge WebView2 Runtime. The UI is embedded in the executable. Node.js is only needed for the optional [artwork generator](tools/art.cjs).

```powershell
cargo build --release --locked
cargo test --release --locked
cargo test --release --locked --test files throughput -- --ignored --nocapture
.\target\release\Hikyaku-Windows.exe
```

Tests write to a unique location under `local/` and retain fixtures. The optional speed test uses roughly 1 GiB. Run on NTFS for alternate data stream coverage.

## Project

The transfer engine and desktop host are Rust. The [Windows bridge](native/windows.cpp) resolves shell folders and renames open files by handle. [HashLib4CPP](vendor/README.md) supplies five legacy compatibility options. See [safety and limitations](docs/safety.md) before using the preview on important data.

*Hikyaku* (飛脚) means courier. The [social preview artwork](docs/social.png) and README banner share the app's folded bird and mountain landscape.
