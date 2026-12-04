# fatshame

See what fills your disk. Fast, free and open source.

fatshame scans a whole drive in a couple of seconds and shows where the space went: a size tree on the left, a treemap on the right, file types in a third tab. No freemium tier, no nag screen.

## Speed

Running as administrator on an NTFS drive, fatshame reads the volume's master file table straight off the disk and parses it on every core, without opening a single folder. Elsewhere (FAT, exFAT, network shares, a subfolder, no admin rights, Linux) it walks the folders in parallel.

Whole-drive scan, same machine (8-core desktop, NVMe SSD), alternated runs, wall time:

| Drive | Files and folders | fatshame | WizTree 4.34 |
| --- | --- | --- | --- |
| System drive, 694 GB used | 3.2 M | **1.6 to 1.9 s** | 4.5 to 4.7 s |
| Data drive, 1.99 TB used | 5.5 M | **2.9 s** | 6.5 to 7.3 s |

Peak memory of the command-line scanner: 267 MB on the system drive, 420 MB on the data drive. File and folder counts match WizTree's within a dozen, bytes on disk within 0.1 %.

## Use

Download `fatshame.exe`, run it, click a drive. Right-click it and choose "Run as administrator" for the fast scan; without admin rights it still works, with the folder walk.

- Double-click a folder in the treemap to zoom in, Backspace to go back up.
- Right-click a row or a tile to open it in Explorer or copy its path.
- The interface follows your system language (English and French).

It draws on the CPU, so it runs on machines without a graphics driver: virtual machines, remote desktop sessions, old PCs.

## Build

```
cargo build --release
```

`crates/scan` holds the engines and the size tree, with a benchmark CLI: `cargo run --release -p fatshame-scan --bin fatshame-cli -- C:\ --json`. `crates/app` is the egui interface.

## License

MIT OR Apache-2.0, at your option. The interface theme and the CPU rasterizer are adapted from [accshift](https://github.com/klNuno/accshift) (MIT), itself built on [egui_software_backend](https://github.com/DGriffin91/egui_software_backend) (MIT OR Apache-2.0).
