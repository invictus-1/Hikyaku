# File safety in the preview

## Where the data goes

- During a copy, Hikyaku creates a new file in the destination with a name ending in `-partial`. A successful transfer renames this file to the final name. A canceled or failed transfer may leave a partial file. Treat it as incomplete.
- Verified transfers hash the source while writing, flush the staged data and hash it again from the destination handle. The final name is assigned only after the digests match. Windows and device caches can still serve read-back. Verification cannot guarantee durable media or protect against later corruption.
- Hikyaku asks Windows to reject conflicting writers on open source files. The final rename never requests replacement of an existing entry. If another program claims a name, the transfer fails or tries a numbered name under Keep both.
- Replace older rechecks the existing file's date, then renames it to a sibling ending in `-previous`. Hikyaku tries to restore it if the next rename fails. The two renames are separate operations. An interruption between them can leave the previous version under its backup name.
- Move writes a verified copy first, then renames the source to a sibling ending in `-moved`. It leaves empty source folders in place. If the source rename fails, both the original and the verified destination can remain.
- To recover a file, check the report for its path and copy the retained version into a separate folder. Compare the contents before deciding which version to use. Very long names may be shortened in the retained filename. Save the JSON report before closing the window. It contains local paths and checksums.

## Scope

Designed for ordinary local files. The scanner rejects reparse points, offline files and EFS-encrypted items. An unsupported or inaccessible folder can stop planning for the entire batch. Once copying starts, individual file errors are recorded and other workers continue. A stopped job may have already published some files.

Creation and modification times, the read-only flag, ordinary directory structure, empty folders and supported named data streams are handled. Verification of named streams is separate from the displayed primary stream digest. Test mode reads the primary stream only. Hikyaku does not replicate security descriptors, ownership, all attributes, compression, sparse allocation or hard link relationships. New files inherit destination permissions. Use an appropriate destination for private files.

The source tree is scanned before transfer. There is no snapshot, persistent queue, restart journal, automatic retry, or whole-batch rollback. Avoid mutable directory trees, hostile shared destinations and concurrent renames. File-level locks do not protect all filesystem aliases or prevent another process changing a file after it is closed.

## Testing before broader deployment

The automated suite covers published checksum vectors, chunked hashing, intentional staged corruption, concurrent publication, conflicting destination policies, locked files, cancellation, source overlap, recovery moves, named streams and Unicode folder trees. It includes a separate throughput test with byte comparisons.

Before relying on the preview for irreplaceable files, test power interruption, free-space exhaustion, removable drives, share disconnects, antivirus interaction and Explorer integration on the target Windows version. Keep an independent backup. For bug reports, use disposable sample paths and redact local reports.
