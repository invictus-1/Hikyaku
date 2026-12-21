# File safety in the preview

**Open investigation.** An endpoint protection notification identified one quarantined recovery file after a disposable replacement test. On subsequent inspection only the previous version remained in that case. A successful read-back applies at the time it runs. Another program can quarantine or remove files afterward, and a recovery copy on the same machine is vulnerable to the same event. Limited testing has resumed with synthetic data. Live move and replacement testing and distribution remain paused.

## Where the data goes

- During a copy, Hikyaku creates a new file in the destination with a name ending in `-partial`. A successful transfer renames this file to the final name. A canceled or failed transfer may leave a partial file. Treat it as incomplete.
- Verified transfers hash the source while writing, flush the staged data and hash it again from the destination handle. The final name is assigned only after the digests match. Windows and device caches can still serve read-back. Verification cannot guarantee durable media or protect against later corruption.
- Hikyaku asks Windows to reject conflicting writers on open source files. The final rename never requests replacement of an existing entry. If another program claims a name, the transfer fails or tries a numbered name under Keep both.
- For moves and files with a destination conflict under Ask or Replace older, Hikyaku records the source file ID, volume serial number and Windows change time. It compares them with the open source before staging. This catches a different file placed at the same path with the original size and modification time. The check also applies when resuming those transfers.
- Both Replace and Replace older require verification. Hikyaku saves the destination file ID, volume serial number, length and modification time and checks them against the open file before the backup rename. A new file appearing after the scan cannot inherit replacement approval. A locked, multiply linked or unidentifiable destination can prevent replacement. Use Skip or Keep both instead. These checks do not detect every possible in-place edit with preserved metadata.
- Replace older rechecks the existing file's date, then renames it to a sibling ending in `-previous`. Hikyaku tries to restore it if the next rename fails. The two renames are separate operations. An interruption between them can leave the previous version under its backup name.
- Move writes a verified copy first, then renames the source to a sibling ending in `-moved`. It leaves empty source folders in place. If the source rename fails, both the original and the verified destination can remain.
- To recover a file, check the report for its path and copy the retained version into a separate folder. Compare the contents before deciding which version to use. Very long names may be shortened in the retained filename. Save the JSON report before closing the window. It contains local paths and checksums.

## After an interruption

An older unfinished move or reviewed collision may lack the new source identity record. An older backup may also have a saved path without a checksum. Recovery marks these unsafe retries **Unavailable** before starting any item in the batch. Leave all files in place, compare both versions independently and start a fresh transfer to an empty folder. Completed jobs with saved digests can still be rechecked. An interrupted publication with recorded checksums can still be inspected and a verified backup can still be restored.

1. Leave the source folder, destination and any siblings ending in `-partial`, `-previous` or `-moved` unchanged. If a drive disconnected, reconnect the original volume before retrying.
2. Open **Recovery** and confirm the recorded route. Choose **Recheck** for a completed job. For an interrupted one, choose **Inspect** when available before considering **Resume**. Inspect leaves the job open. Resume can write files. If the previous version is present under its backup name and the destination is empty, Resume verifies recorded checksums before restoring it.
3. If the file report says that a backup is missing, changed or ambiguous, stop and save the report. Compare independent copies in a separate folder. Never treat a partial as complete. Older approved jobs may lack a file ID. Review those collisions again in a new transfer after accounting for both versions.

## Scope

Designed for ordinary local files. The scanner rejects reparse points, offline files and EFS-encrypted items. An unsupported or inaccessible folder can stop planning for the entire batch. Once copying starts, individual file errors are recorded and other workers continue. A stopped job may have already published some files.

Creation and modification times, the read-only flag, ordinary directory structure, empty folders and supported named data streams are handled. Verification of named streams is separate from the displayed primary stream digest. Test mode reads the primary stream only. Hikyaku does not replicate security descriptors, ownership, all attributes, compression, sparse allocation or hard link relationships. New files inherit destination permissions. Use an appropriate destination for private files.

The source tree is scanned before transfer. There is no filesystem snapshot, persistent queue, unattended retry or whole-batch rollback. Avoid mutable directory trees, hostile shared destinations and concurrent renames. File-level locks do not protect all filesystem aliases or prevent another process changing a file after it is closed.

## Inspecting an interruption

The development build offers **Inspect** for readable interrupted jobs with saved verification records. It checks recorded destination, retained original and previous version paths, including a backup recorded before the incoming file was published. It never resumes a transfer, restores a backup or appends to the journal. Missing or mismatched paths appear separately in the file report. A missing planned recovery name can mean that its rename did not happen. Check the original location as well.

**Saved checksums match** covers the reported paths only. Bytes without a saved checksum, unverified entries, and incomplete staging files are outside that result. Review the report before deciding whether to resume. If the journal is unavailable, preserve it and use an independent manifest.

The development build also checks the identities and sizes of names after a replacement, backup restoration or verified move while the relevant handles remain open. A failed name check stops further dispatch and preserves the error in the report. Concurrent operations may already have completed. Moves decline multiply linked or unidentified source files. [Isolated checks](notes.md#21-december-2026--final-validation) covered changed file identity and safety stops. Live hard-link substitution, moves and replacements remain open. These safeguards cannot prevent later quarantine or deletion by another program.

## Restarting an interrupted job

Copy and Move save an append-only plan and progress records in `%LOCALAPPDATA%\Hikyaku\Jobs`. These records contain file paths, sizes and, for newly verified files, checksums and named stream names and checksums, including for completed jobs. They stay local and are retained. Do not share them without reviewing their contents. Checksums detect damaged records. They cannot authenticate records altered by someone who controls the account.

Open **Recovery** from the transfer screen and review the saved route and policy. Nothing is replayed automatically. Before resuming, Hikyaku rechecks completed files with recorded checksums, including retained originals and previous versions. A missing, unreadable or changed file blocks the retry before any unfinished transfers start. The report names the first problem. This can take time on a large job. Earlier records without checksums cannot receive this check.

Completed files are never recopied by Resume. For unfinished files, Hikyaku checks source length and modification time, checks the identity and link count of a saved partial, then compares the full saved prefix before appending. The final staged copy gets a full read-back. A copy originally started with verification off uses BLAKE3 on resume.

Files below 1 MiB and partials containing named streams restart in new staging files. If the recorded previous version exists and the destination is absent, recovery can restore it only after matching the saved length, checksum and named streams. A filename alone is insufficient. Ambiguous replacement states require review. Files that were published just before a crash can already be present even if the final journal update never reached disk. Keep both may produce duplicates. A damaged or truncated journal is unavailable for replay. Preserve the original files, partials and backups for manual inspection.

## A move interrupted after publication

Before renaming the source, Hikyaku flushes a journal entry containing the final destination, intended recovery name and verified checksums for the primary and named streams. If completion is interrupted at this point, Resume first checks whether the original path is still occupied. If it is, the job stays open. Inspect both locations and the retained paths before starting a separate transfer.

When the original path is absent, Resume rechecks the destination and retained copy, plus any prior version with a saved digest. Missing files and digest mismatches stop the retry. If all checks pass, the report shows **Recovered**. Only a journal entry is added for that file. Earlier interrupted publication records that lack checksums require review. A crash before publication is recorded can still leave an ambiguous result.

For a verified numbered copy the actual path and the checksum are now stored in one completion record. Older builds may reject these new journal records. Keep the matching build and job directory when investigating an interruption.

## Rechecking a completed transfer

Choose **Recovery → Recheck** and review all sources and the destination. The window loads up to five completed jobs with saved checksums at a time. Search applies only to loaded records. Use **Load older transfers** to extend the search. A locked or damaged record can appear as **Unavailable**. Leave it in place and reopen Recovery after any other transfer window has finished.

Before Inspect, Recheck or Resume, the desktop app compares the saved record with the version that produced the displayed row. A change stops the action and requires a fresh review. This check detects stale records. It does not authenticate their origin or establish that files on disk are still intact.

Recheck opens the journal and files for reading only. A verified move produces separate results for the destination and the retained original. Keep both uses the final numbered name. Missing, unreadable or different files are reported individually.

For verified replacements in new saved jobs, Hikyaku reads the previous version through the file handle used for renaming, records the checksum of the primary stream and any named streams, and flushes the journal before the rename. Recheck reports the previous version separately from the incoming file and any retained move original. Recovery also checks that recorded version before attempting to restore an interrupted replacement.

Skipped files, older records without checksums and unverified copies are excluded. A resumed job can contain both verified and unverified files. Only verified entries are checked. Keep an independent copy of anything important.

If a file is missing, stop further changes, inspect the paths in the report and check your security software's event history. Recheck cannot recover quarantined data or determine which program changed it.

## Testing before broader deployment

The automated suite covers published checksum vectors, chunked hashing, intentional staged corruption, concurrent publication, conflicting destination policies, locked files, cancellation, source overlap, recovery moves, named streams and Unicode folder trees. It includes a separate throughput test with byte comparisons.

Before relying on the preview for irreplaceable files, test power interruption, free-space exhaustion, removable drives, share disconnects, antivirus interaction and Explorer integration on the target Windows version. Keep an independent backup. For bug reports, use disposable sample paths and redact local reports.
