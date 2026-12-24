# Speed

## How the scan works

fatshame has three ways to read a drive and tries them in this order:

1. The master file table. NTFS keeps one record per file in a hidden file
   called `$MFT`. fatshame reads that file straight from the volume, on up to
   8 threads, and opens no folder at all. Reading a volume directly takes
   Windows, an NTFS drive and administrator rights.
2. The file layout query. If the table cannot be read, Windows can list the
   same records (`FSCTL_QUERY_FILE_LAYOUT`). It needs administrator rights too.
3. The folder walk. Everywhere else, fatshame opens each folder, on up to 8
   threads. It is the only way on macOS, on Linux, on exFAT or network drives,
   for a single folder, and without administrator rights.

Hard links count once, compressed and sparse files count for the clusters they
use, and links to other folders are not followed.

## The measure in the README

| NTFS drive | Files and folders | fatshame | WizTree 4.34 |
| --- | --- | --- | --- |
| System drive | 3.2 million | 1.6 to 1.7 s | 4.0 to 4.3 s |
| Data drive | 4.4 million | 2.7 s | 5.3 to 5.4 s |

- When: before version 0.1.0. The scanner has changed since, so these are not
  the times of the released version.
- Computer: one desktop PC with an 8-core processor and an NVMe SSD.
- Programs: fatshame as administrator, reading the file table, and WizTree 4.34,
  in alternated runs.
- Time: wall time of a scan of the whole drive. The number of runs and the way
  WizTree was timed were not written down.
- Memory: the command-line scanner peaked at 267 MB on the system drive and
  354 MB on the data drive.
- Agreement: file counts within a handful, bytes on disk within 0.1 %. On the
  data drive the two programs disagree on the sum of file lengths, and the
  reason is not known yet.

The app runs the same scan, then sorts the files by type before it shows the
map. On a drive of 2.6 million items that step took 85 ms.

What was not measured: hard disks, SATA SSDs, laptops, the folder walk against
another program, and tools other than WizTree.

## Time your own drive

In a terminal opened as administrator, from a clone of this repository:

```
cargo run --release -p fatshame-scan --bin fatshame-cli -- C:\ --json
```

`ms` is the time, `engine` the way that was used (`mft`, `ntfs` or `walk`) and
`peak_memory_bytes` the memory. `--engine walk` forces the folder walk. Run each
program several times and in alternation. The first way reads the disk every
time, without the cache of Windows; the folder walk is faster on its second run,
because Windows still holds the folders in memory.

If your numbers differ from these, an issue with both outputs is welcome.
