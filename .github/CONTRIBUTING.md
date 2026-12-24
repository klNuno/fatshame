# Contributing

## Build and run

You need a stable [Rust](https://rustup.rs) toolchain and what it links with:

- Windows: the Visual Studio Build Tools, with "Desktop development with C++".
- macOS: the command line tools, `xcode-select --install`.
- Linux: a C compiler, such as `gcc`.

```
cargo run --release
```

`crates/scan` reads the drives and builds the tree of sizes. `crates/app` is
the interface. The scanner also builds as a command-line program, handy for
timings:

```
cargo run --release -p fatshame-scan --bin fatshame-cli -- C:\ --json
```

## Before a pull request

CI runs these on Windows, macOS and Linux with warnings as errors:

```
cargo clippy --workspace --all-targets
cargo clippy -p fatshame --features shot --all-targets
cargo test --workspace
cargo test -p fatshame --features shot
```

It then opens the real window on each system and drives it with the scripts in
[`.github/scripts`](scripts). You do not need to run those yourself.

`cargo fmt` is not used here: keep the style of the lines around yours.

## Captures

The `shot` feature draws the app to a file, without a window or a graphics
card, on a made-up drive:

```
cargo run --release -p fatshame --features shot -- --lang en --tree .github/assets/demo-drive.txt --drives "C:|C:|Windows|953|259" --shot out.png --size 1280x800 --ppp 2 --play wait:0
```

`--theme og` draws the other theme. A change to the interface needs a capture of
both themes in its pull request, from this drive and not from your own disk.

## What is welcome

- Bug fixes, with a test when the bug can be reproduced in one.
- A faster or more exact scan, with the timings before and after, the drive and
  the number of files.
- Tests on systems that nobody has tried yet: Wayland, Windows on ARM, unusual
  file systems.
- Another language: every text is in `crates/app/src/i18n.rs`.

Open an issue before you write a new feature. fatshame shows what takes the
room, and moves what you picked to the trash. It will not pick for you, run in
the background or use the network.

By sending a change you agree to license it under MIT or Apache-2.0, like the
rest.
