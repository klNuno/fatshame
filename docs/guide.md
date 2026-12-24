# Guide

## Opening it

### Windows

Run `fatshame.exe` and click a drive. For the fast scan it needs administrator
rights: right-click the file and choose Run as administrator, or use the button
on the drives page or beside the path of a result, which restarts it that way.
Without them the scan opens the folders one by one, and the folders your
account cannot read show as locked.

### macOS

Unzip `fatshame-macos.zip` and open `fatshame.app`. The first time, macOS
refuses: open System Settings, Privacy & Security, and click Open Anyway at the
bottom. On macOS 11 and 12, open System Preferences, Security & Privacy, General.

Without Full Disk Access some folders stay closed and show as locked. The button
on the drives page opens the setting. A scan of the startup disk covers its
system and data volumes, once each.

### Linux

Unpack the archive and run `./fatshame`. `./install.sh` copies it to
`~/.local/bin` with a menu entry; `sudo env PREFIX=/usr/local ./install.sh` does it
for every user. It needs glibc 2.35 or later (Ubuntu 22.04, Debian 12).

It also needs `libxkbcommon-x11-0`, the Debian and Ubuntu name of the package.
The desktops of Debian 12 install it. On a smaller setup without it, fatshame
stops at launch with "Library libxkbcommon-x11.so could not be loaded".

Each mounted file system shows as a drive, and a scan stays on the one it
started on. On Btrfs it also stays in its subvolume. Only one subvolume of a disk
is listed, so when `/home` is another one, the scan of `/` does not count it: use
Pick a folder on the drives page.

## Reading the map

- A rectangle is a file, drawn as big as the room it takes on the disk. Its
  color is its type, the same as along the bottom.
- A folder that holds little besides one subfolder shows as one frame with both
  names.
- What is too small to draw is counted in a striped tile.
- Zooming draws a smaller part of the drive, so details appear as you go in.

## Keys and mouse

| Do this | To |
| --- | --- |
| Click a folder on the map or in the list | Zoom into it |
| Backspace, or the back button of the mouse | Go back up |
| Click the arrow of a folder in the list | Open it without zooming |
| Ctrl+F, Cmd+F on macOS | Search inside the folder in view |
| Click a type along the bottom | Light it on the map and list its files |
| Click an extension above that list | Keep only that extension |
| Right-click | Show in the file manager, copy the path, move to the trash |
| Delete | Ask to move the selected file or folder to the trash |
| F5 | Scan again and come back to the same folder |

The drives are tabs in the title bar. The last result stays in memory while you
look at the drives, and is gone when you close the window.

## Moving to the trash

fatshame always asks before it moves anything, and it uses the system's own
Recycle Bin or Trash, so you can restore from there. System files and folders,
your home folder and everything above them are refused, also when a link leads
to them.

On Windows, the Recycle Bin cannot hold everything, a file bigger than the bin
for one. Windows then warns you, and deletes the file for good if you accept.

Space comes back when you empty the trash. After you move a file with several
hard links, the totals can be wrong until the next scan.

## Settings

The gear holds the theme and the language: your system's, English or French.
They are the only things fatshame saves, in one small text file:

| System | File |
| --- | --- |
| Windows | `%APPDATA%\fatshame\settings` |
| macOS | `~/Library/Application Support/fatshame/settings` |
| Linux | `~/.config/fatshame/settings` |
