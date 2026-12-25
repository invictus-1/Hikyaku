# File safety

What Hikyaku does to your files, step by step, and what it doesn't promise.

## One copy

1. The original is opened so that nobody can change it while it is read. If its size or time has changed since the start, it is reported and not copied.
2. The copy is written under a temporary name in the folder it belongs to.
3. Its blocks are flushed to the drive, then read back from the drive itself, past Windows' memory. Each block is compared with what was read from the original. A wrong block is written again, twice at most.
4. Times and attributes are set. Extra streams of a file, such as Windows' "from the internet" mark, are copied and checked as well.
5. Only now the copy gets its real name, in one step, and only if that name is still free.

With the check switched **Off**, step 3 only flushes. That is faster, and a drive that damages what it stores goes unnoticed.

## Replacing

The file that was there is first renamed into **Replaced files** with the date, inside the destination, under its own name and folder. Then the new one takes its place. Interrupted between the two, Resume finishes it. You decide when that folder can go.

## Moving

- **On the same drive** a move is a new name. No data is copied. If you chose that the originals stay, it is copied and checked as to another drive.
- **To another drive** everything is copied and checked. Then each original is looked at once more: if it changed since, it stays. The others go to the Recycle Bin, or are deleted, or stay, as you chose.
- A drive without a Recycle Bin, such as most USB sticks, keeps its originals and says so. Hikyaku never lets Windows delete them for good unless you chose **Delete**.

A move can't be combined with **Off**.

## Interruptions

Every transfer writes a record of what it is about to do and what is done. If the last line was cut off, it is ignored.

**Resume** looks at the files, not only at the record. Finished ones are left alone, an unfinished large one goes on after what is proven, and a file that somebody else has put there is never touched. **Recheck** only reads. **Remove** takes a transfer out of the list with its unfinished copies.

## How it was tested

On clean Windows PCs with nothing of value on them, version 1.0.0 copied, moved and replaced made-up files and was interrupted on purpose, on NTFS, exFAT, FAT32 and a network folder:

| What happened in the middle | How often |
|---|---:|
| The program was ended | 187 |
| The drive ran full | 18 |
| The drive was taken away | 21 |
| Windows stopped dead, as in a power cut | 2 |

Windows was also stopped dead right after Hikyaku had called a copy finished. After each interruption every file had to exist whole in one place at least, and nothing unfinished could carry its final name. Then **Resume** had to deliver everything and leave no unfinished copies behind. All of that held. The programs that do this are `examples/torture.rs` and `tests/testpc`.

These were virtual PCs and drives. No test can speak for every drive, cable and USB case.

## Limits

- Hikyaku can't see a drive's own cache. It asks the drive to write everything out, and most do. Some USB cases say they did when they didn't: use **Safely remove**.
- Reading back proves what the drive holds now, not that it will hold it next year. Keep a backup of what you can't replace. **Recheck** and **Test** help to find silent damage.
- Files that are open and locked by another program are reported, not copied.
- Links, junctions and files that exist only in the cloud are reported and left alone.
- Permissions and compression of the original aren't carried over. Files that Windows encrypted for your account (EFS) are reported and left alone, because a copy would lose that protection.
- On FAT drives a file can't be 4 GB or larger, and times are kept to two seconds. Hikyaku says so before it starts writing such a file.
