<p align="center">
  <img src="crates/app/assets/icon-256.png" alt="" width="88" height="88">
</p>
<h1 align="center">fatshame</h1>
<p align="center">See what fills your disk. Free, open source, one file to run.</p>
<p align="center">
  <a href="#download">Download</a> ·
  <a href="#speed">Speed</a> ·
  <a href="docs/guide.md">Guide</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset=".github/assets/theme-dark.webp">
    <img src=".github/assets/demo.webp" alt="fatshame showing a drive with 694 GB used as nested rectangles. A click zooms into the user's folder, another into Virtual machines, where one 61.2 GB file fills most of the map. Back at the drive, a click on Video lights up the videos and lists them by size." width="100%">
  </picture>
</p>

Unlike WizTree, fatshame is open source and free at work. Unlike WinDirStat, it
also runs on macOS and Linux.

Every file is a rectangle as big as the room it takes on the disk, inside its
folder. On an NTFS drive, run as administrator, fatshame reads the master file
table instead of opening folders: a drive of 3.2 million files and folders took
under two seconds in our test.

## Download

| Your computer | File |
| --- | --- |
| Windows 10 or 11, 64-bit | [fatshame.exe](https://github.com/klNuno/fatshame/releases/latest/download/fatshame.exe) |
| macOS 11 or later, Apple silicon or Intel | [fatshame-macos.zip](https://github.com/klNuno/fatshame/releases/latest/download/fatshame-macos.zip) |
| Linux, x86-64, glibc 2.35 or later | [fatshame-linux-x86_64.tar.gz](https://github.com/klNuno/fatshame/releases/latest/download/fatshame-linux-x86_64.tar.gz) |

[SHA256SUMS.txt](https://github.com/klNuno/fatshame/releases/latest/download/SHA256SUMS.txt)
holds the checksum of each file.

There is nothing to install and no account. fatshame makes no network
connection. Windows and macOS warn at the [first launch](#first-launch).

## Speed

Time to scan a whole drive on the same PC. An item is a file or a folder.

| NTFS drive | fatshame | WizTree 4.34 |
| --- | --- | --- |
| 3.2 million items | 1.6 to 1.7&nbsp;s | 4.0 to 4.3&nbsp;s |
| 4.4 million items | 2.7&nbsp;s | 5.3 to 5.4&nbsp;s |

Measured before version 0.1.0 on an 8-core desktop with an NVMe SSD: alternated
runs, wall time, fatshame as administrator. File counts agree within a handful
and bytes on disk within 0.1 %. No other computer, hard disk or program has
been compared yet. [How the scan works, what was measured, and how to time your
own drive](docs/speed.md).

## What it does

- Click a folder on the map to zoom in, and press Backspace to go back up. The
  folder list beside the map follows.
- Search for a name inside the folder in view, or list its 500 biggest files.
- Click a file type along the bottom to light it on the map and list its
  files.
- Right-click a file or a folder to show it in Explorer, the Finder or your
  file manager, to copy its path, or to move it to the Recycle Bin or the
  Trash. fatshame asks first and refuses system folders. If the Recycle Bin
  cannot hold a file, Windows warns you before it deletes it for good.
- It draws on the processor, so it also runs in a virtual machine, over remote
  desktop or on a PC without a graphics driver.

There are two themes: Dark, above, and OG, for those who miss glass and grass.

<p align="center">
  <img src=".github/assets/theme-og.webp" alt="The same drive in the OG theme: glossy tiles and glass panels over a blue sky and a green hill" width="100%">
</p>

The names, the sizes and the scan time on both pictures are made up.

## What it does not do

- The fast scan needs Windows, an NTFS drive and administrator rights. For
  everything else (macOS, Linux, exFAT, network shares, a single folder, no
  administrator rights) fatshame opens the folders one by one on up to 8
  threads, which takes much longer on a full drive.
- Past two million files it uses more than 200 MB of memory.
- On Btrfs, a scan stops at other subvolumes, often `/home`, and they are not
  listed as drives: pick them as folders.
- It finds no duplicates, exports nothing and does not follow changes while it
  is open: press F5 to scan again.
- The interface is in English and French only.
- On Linux it was tested on X11, never on Wayland.

## First launch

fatshame has no paid certificate, so Windows and macOS stop it once.

- Windows: if "Windows protected your PC" appears, click More info, then Run
  anyway. For the fast scan, right-click `fatshame.exe` and choose Run as
  administrator.
- macOS: unzip and open `fatshame.app`. When macOS refuses, open System
  Settings, Privacy & Security, and click Open Anyway at the bottom. On macOS 11
  and 12 the button is in System Preferences, Security & Privacy, General.
- Linux: unpack the archive and run `./fatshame`, or `./install.sh` to add it
  to your menu. On Debian or Ubuntu without a desktop, install
  `libxkbcommon-x11-0` first.

The binaries are built and tested by
[GitHub Actions](.github/workflows/release.yml) from the tagged source.

## Build

With a stable [Rust](https://rustup.rs) toolchain and a C compiler (on Windows,
the Visual Studio Build Tools):

```
cargo build --release
```

The program is `target/release/fatshame`. On macOS,
`packaging/macos/bundle.sh target/release/fatshame dist` wraps it in
`dist/fatshame.app`. [CONTRIBUTING.md](.github/CONTRIBUTING.md) lists the
checks a change has to pass.

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

The icons, the window code and the CPU rasterizer come from
[accshift](https://github.com/klNuno/accshift) (MIT). The rasterizer started as
[egui_software_backend](https://github.com/DGriffin91/egui_software_backend)
(MIT or Apache-2.0). On macOS and Linux the text is set in
[Inter](https://rsms.me/inter/) (SIL Open Font License 1.1).
