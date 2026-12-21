# Distribution review

**Local preparation only.** No installer, signing, tagging, public binary upload or update installation is part of these tools. The current work awaits the [final validation pass](final-validation.md).

## Project and dependency notices

Hikyaku's original code uses [GPL-3.0-only](../LICENSE). The [SPDX identifier](https://spdx.org/licenses/GPL-3.0-only.html) selects version 3 only. The generic example near the end of the unmodified license text does not change that choice. Third-party material retains its own terms.

| Component | Evidence to retain | Review before distribution |
| --- | --- | --- |
| Rust dependencies | Exact Cargo.lock pins, dependency inventory, upstream notices and registry archives | Review the resolved Windows graph and license expressions. Build dependencies may differ from linked components. |
| HashLib4CPP | Vendored headers, revision in [vendor notes](../vendor/README.md) and MIT notice | Include the source used by the native bridge. |
| WebView2 Rust bindings | Wrapper revision and upstream MIT text | Verify the three crate revisions against the license pins. |
| Microsoft x64 loader | Static library digest, SDK LICENSE.txt and NOTICE.txt | Check the exact loader, applicable terms and source availability. Resolve any GPL compatibility questions before public binaries. |
| WebView2 Runtime | Existing Windows prerequisite | The ZIP does not redistribute the Runtime. Revisit its terms if packaging changes. |
| Artwork and icons | Project originals and generation script | Confirm rights and licensing for all final artwork. |

The x64 MSVC bindings in webview2-com-sys 0.39.1 select WebView2LoaderStatic.lib. Microsoft describes [static and dynamic loader distribution](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution). [The SDK license](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47/License) calls for retaining the copyright, conditions and disclaimer with binary distributions and restricts endorsement. The packager pins the SDK's native x64 static archive and both notice files to the [1.0.3800.47 package](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47). A digest mismatch stops packaging for review.

## Local release materials

From a clean, approved Windows x64 commit with dependencies cached, use the [preview procedure](preview.md). After the final checks, run `python -B tools/sources.py` from that same commit. It expects the local preview ZIP and SHA-256 sidecar. Each output name is exclusive. Keep earlier materials in their original folders.

The source ZIP contains the tracked Git tree under Hikyaku, Cargo registry archives under crates, a build record and a SHA-256 inventory. The tool obtains package names from the locked Windows dependency graph and compares each registry archive with Cargo.lock. A missing or mismatched dependency stops staging. The archive excludes untracked work, user Cargo configuration, local logs, transfer fixtures and Git history. Review the tracked files and third-party payloads before any upload.

To rebuild, extract to a new folder, open the Hikyaku directory and follow the [Windows build prerequisites](../README.md#build-on-windows). Build with `cargo build --locked --release --target x86_64-pc-windows-msvc --bin Hikyaku-Windows`. Cargo can use the pinned public registry or an already populated local cache with `--offline`. The separate .crate files are source evidence and do not automatically configure an offline registry. Record toolchain versions, native SDK versions and the exact source revision with the release.

For a future public download, plan to provide the matching Corresponding Source alongside each binary at no additional cost. Review [GPLv3 sections 1 and 6](../LICENSE) for coverage and distribution options. A ZIP of a precompiled library alone does not establish that its preferred source for modification is available. Review static dependencies, required scripts, any applicable system library exclusions, and any necessary permissions. Keep release approval open until these questions are resolved.

## Signing and rollback

1. Keep the original unsigned file and package intact. If signing is authorized later, use a fresh staging copy, the selected publisher identity and a trusted timestamp service. No secrets belong in the repo or logs.
2. Use the Windows SDK [SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) with SHA-256 file and timestamp digests. Independently verify the publisher, signature chain and timestamp on the extracted executable with the Windows Authenticode policy. Record any warnings as open issues.
3. Generate the final per-file hashes after signing, then hash the completed ZIP and source archive independently. Confirm the source revision matches. The current preview packager labels artifacts unsigned and cannot produce a signed release.
4. Preserve the last known build, settings and job records. Follow the [side-by-side rollback guide](preview.md#trial-and-rollback). A program rollback cannot undo a transfer.
