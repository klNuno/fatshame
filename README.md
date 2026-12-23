# fatshame

See what fills your disk. Fast, free and open source.

fatshame scans a whole drive in a couple of seconds and shows where the space went: a map where every file is a rectangle as big as the room it takes on disk, inside its folders, with the whole tree beside it and the file types along the bottom. No freemium tier, no nag screen.

## Speed

Running as administrator on an NTFS drive, fatshame reads the volume's master file table straight off the disk and parses it on every core, without opening a single folder. Elsewhere (FAT, exFAT, network shares, a subfolder, no admin rights, macOS, Linux) it walks the folders in parallel.

Whole-drive scan, same machine (8-core desktop, NVMe SSD), alternated runs, wall time:

| Drive | Files and folders | fatshame | WizTree 4.34 |
| --- | --- | --- | --- |
| System drive, 694 GB used | 3.2 M | **1.6 to 1.7 s** | 4.0 to 4.3 s |
| Data drive, 1.87 TB used | 4.4 M | **2.7 s** | 5.3 to 5.4 s |

Peak memory of the command-line scanner: 267 MB on the system drive, 354 MB on the data drive. File counts match WizTree's within a handful, bytes on disk within 0.1 %.

## Use

fatshame runs on Windows, macOS and Linux. Nothing is signed with a paid certificate, so Windows and macOS ask before they open it the first time.

- **Windows**: download [`fatshame.exe`](https://github.com/klNuno/fatshame/releases/latest/download/fatshame.exe), run it, click a drive. If SmartScreen stops it: More info, Run anyway. Right-click it and choose "Run as administrator" for the fast scan; without admin rights it still works, with the folder walk. A button on the drives page, and beside the path of a result, restarts it as administrator.
- **macOS**: unzip [`fatshame-macos.zip`](https://github.com/klNuno/fatshame/releases/latest/download/fatshame-macos.zip) and open `fatshame.app`. The first time macOS refuses: open System Settings, Privacy & Security, and click Open Anyway at the bottom. Without Full Disk Access some folders stay closed and show as locked; the button on the drives page opens the system setting. Scanning the startup disk covers both its system and data volumes once.
- **Linux**: unpack [`fatshame-linux-x86_64.tar.gz`](https://github.com/klNuno/fatshame/releases/latest/download/fatshame-linux-x86_64.tar.gz) and run `fatshame`, or `install.sh` for a menu entry. It needs glibc 2.35 or later (Ubuntu 22.04, Debian 12). Each mounted file system shows as a drive; a scan stays on the file system it started on.

Then:

- Click a folder on the map to zoom in, Backspace or the back mouse button to go back up. A folder that holds little besides one subfolder shows as one, with both names. What is too small to draw is counted in a striped tile.
- The list beside the map follows it: a click on a folder zooms there, the arrow opens or closes it without zooming.
- Search by name inside the folder in view, or switch to its 500 biggest files.
- Click a type along the bottom to light it on the map and list its files, then an extension to narrow them down.
- Right-click anything to show it in Explorer, the Finder or the file manager, copy its path, or move it to the trash. The trash always asks first, and system files and folders are left alone.
- The drives are tabs in the title bar. The last result stays in memory while you look at the drives; F5 scans again and comes back to the same folder.
- The gear holds the theme and the language (your system's, English or French). Two themes: a dark one, and OG, Frutiger Aero with its glass, gel and grass.

It draws on the CPU, so it runs on machines without a graphics driver: virtual machines, remote desktop sessions, old PCs.

## Build

```
cargo build --release
```

On Linux the build needs nothing beyond Rust. On macOS, `packaging/macos/bundle.sh target/release/fatshame dist` wraps the binary in `dist/fatshame.app`.

`crates/scan` holds the engines and the size tree, with a benchmark CLI: `cargo run --release -p fatshame-scan --bin fatshame-cli -- C:\ --json`. `crates/app` is the egui interface.

## License

MIT OR Apache-2.0, at your option. The icons, the window code and the CPU rasterizer are adapted from [accshift](https://github.com/klNuno/accshift) (MIT), itself built on [egui_software_backend](https://github.com/DGriffin91/egui_software_backend) (MIT OR Apache-2.0). On macOS and Linux the text is set in [Inter](https://rsms.me/inter/) (SIL Open Font License 1.1, `crates/app/assets/fonts/OFL.txt`).
