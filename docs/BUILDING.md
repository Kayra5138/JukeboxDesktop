# Building Jukebox Desktop

Linux, Windows and macOS, in Rust with [Slint](https://slint.dev) for the interface.

## Building and running

Slint carries a patch for the glass's lens (see [patches/README.md](../patches/README.md)); fetch and patch it once
after cloning:

```sh
scripts/vendor-slint.sh
cargo run --release
```

The code is a Cargo workspace: the app's logic in `src/` (the `jukebox-logic` library), the
window as Slint makes it from `ui/` in `crates/ui` (`jukebox-ui`: some 60 MB of generated Rust,
built apart and at a lighter optimisation, and again only when a `.slint` file changes), and the
program, the window's side of everything, in `crates/app` (`jukebox-desktop`). `cargo test` runs
every test, quick to build (`[profile.test]`); `cargo test -p jukebox-logic` the logic's alone,
without building the window. The tests that time sound or frames, or read a whole library, are
ignored and say why; `cargo test --release -- --ignored <name>` runs one.

The renderer is Skia, the one that draws the glass's blur and lens. Another can be chosen to
compare, without the lens: `SLINT_BACKEND=winit-femtovg` (OpenGL), `winit-femtovg-wgpu`,
`winit-software` (no blur either).

## The library

The music is a folder: the phone's `library:root` setting under the home folder (`~/Music/Jukebox`
unless set). The database (`~/.local/share/jukebox/jukebox.db` on Linux) is the phone's, made
by the phone's own migrations; the library's cache (`~/.cache/jukebox/library.db`) can be
deleted and is made again from the files. `JUKEBOX_PLACEHOLDER=1` shows two thousand made-up
songs instead, the same every time.

## Themes and measures

The colours, corners and sizes are the Android app's, read from its TypeScript
(`src/lib/theme` in
[JukeboxAndroid](https://github.com/Kayra5138/JukeboxAndroid)) and written to `theme/*.json`, with its icons copied
into `ui/icons/`. After changing them there:

```sh
node --no-warnings scripts/export-phone.mjs ../JukeboxAndroid
```

`crates/ui/build.rs` turns `theme/measures.json` into `ui/generated/measures.slint` (the
`Measures` global); `crates/app/src/theme.rs` puts a theme from `theme/themes.json` into the `Theme` global at run
time, so a theme chosen in Settings changes everything at once.

## Hot reload

Build with the `hot` feature and `SLINT_LIVE_PREVIEW=1`, and the running window reloads every
`.slint` file under `ui/` as it is saved, without a rebuild:

```sh
SLINT_LIVE_PREVIEW=1 cargo run -p jukebox-desktop --features hot --target-dir target/hot
```

(A target directory of its own, so that switching between the two does not rebuild everything.)

## Measuring

`JUKEBOX_BENCH=<seconds>` scrolls the list at a steady 2000 px a second for that long and prints
the frame times and the memory, then quits:

```sh
JUKEBOX_VISIBLE=1 JUKEBOX_BENCH=15 cargo run --release
```

A window opened to measure or to draw to a file is named `jukebox-desktop-test`; a KWin window
rule can send it to another desktop, unfocused, out of the way. It draws no frames there, so
measuring frames takes `JUKEBOX_VISIBLE=1`, which keeps it in sight.

The mini player shows the same numbers live, once a second. `JUKEBOX_THEME=<id>` starts in another theme (`light`, `dark`, `frost`, `aero`…),
`JUKEBOX_TAB=<0–3>` on another tab, `JUKEBOX_MAXIMIZED=1` maximized. `JUKEBOX_LENS_OFF=1` and
`JUKEBOX_BLUR_OFF=1` take the glass's lens or blur away, to see what each does.

`JUKEBOX_SNAPSHOT=<file.png>` has the app draw its window to a file and close
(`JUKEBOX_SNAPSHOT_AT=<seconds>` when); `scripts/snapshots.sh` does every tab in a few themes on
one sheet, `scripts/memory.sh` measures the memory of every tab.

## The themes' photographs

Some of the themes' photographs are used with their maker's permission, given for Jukebox, and are
not under the GPL (`THIRD_PARTY_NOTICES.md` says which). To pass on a copy without them, delete
them from `ui/backdrops/`: `build.rs` takes in whatever is there, and the themes left without one
have a plain page behind the glass.

## Licences

`THIRD_PARTY_LICENSES.txt` holds the licence of every crate built in. After adding or updating a
dependency, write it again with `scripts/licences.sh`
(`cargo install cargo-about --locked --features cli` first).

## Packaging

[cargo-packager](https://github.com/crabnebula-dev/cargo-packager) makes each system's own
packages, configured in `crates/app/Cargo.toml` (`package.metadata.packager`): an AppImage and a
`.deb` on Linux, an NSIS installer on Windows, the `.app` and a `.dmg` on macOS. It builds the
`dist` profile first (the release build without what only a debugger reads).

**Linux**, on your own machine, with Docker running:

```sh
scripts/package-linux.sh
```

It builds in a container of Ubuntu 22.04 (`packaging/linux/Dockerfile`), so that the packages open
there and on everything newer: built straight on a newer system, they would ask for its glibc.
`--test` runs the tests in there first.

**Windows and macOS**: `.github/workflows/build.yml` tests and packages on both and keeps the
packages as the run's artifacts. It runs only when started by hand (Actions, Build, Run workflow).
On either system itself:

```sh
cargo install cargo-packager --locked
cargo packager --profile dist
```

The icons in `packaging/icons/` are the Android app's (`assets/images/icon.png`, the icon its
`app.json` names), made into PNGs, an `.ico` and an `.icns` by `scripts/make-icons.sh ../JukeboxAndroid`
(ImageMagick); beside them, in `packaging/icons/hicolor/`, a white one on nothing made from the
layer Android tints for its themed icons (`android-icon-monochrome.png`), installed under the
icon name `jukebox-desktop-symbolic` for a panel or a launcher to be given instead of the full
one. The window carries the full icon itself; on Wayland the taskbar finds it by the app id,
`jukebox-desktop`, in an installed `jukebox-desktop.desktop`, which the packages put in and which
`bash scripts/install-icon.sh` puts in this user's folders for a build run from here.

The database and the cache are where each system keeps such things: on Windows
`%APPDATA%\Jukebox\data` and `%LOCALAPPDATA%\Jukebox\cache`, on macOS
`~/Library/Application Support/Jukebox` and `~/Library/Caches/Jukebox`. The music folder is
under the home folder on each, as on Linux.
