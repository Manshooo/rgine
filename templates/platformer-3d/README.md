# platformer-3d

A short platformer for exercising the Phase 4 game APIs. Cross the gaps, collect the four coins and touch the violet marker to set a checkpoint. A fall before the checkpoint sends you back to the start. After activation, a fall sends you to the marker. Collected coins stay collected until you restart the level.

From the repository root, run the game.

```sh
cargo run --locked -p platformer-3d
```

| Input | Action |
| --- | --- |
| A / D or Left / Right | Move |
| Space | Jump |
| Esc or P | Pause or resume |
| Tab or Shift+Tab, then Enter or Space | Choose a pause-menu button |
| Click | Activate a pause-menu button |

Pause freezes movement and physics while the menu accepts input. **Restart level** returns to the start, clears the checkpoint and restores the coins.

Cargo resolves the platform and coin prefabs from `assets/level.scene.ron` during the build. The development executable embeds the compiled scene, the XML/CSS interface and the [ABeeZee font](assets/fonts/ABeeZee-OFL.txt). The HUD, pause menu and gameplay input use the same paths in the desktop game and the fixed-step tests.

```sh
cargo test --locked -p platformer-3d
```

## Android

The APK requires Android 8.0 (API 26) or later for the AAudio output used by Kira.

Use Android SDK Platform 35, Build Tools 35.0.0, Platform-Tools for `adb`, and a
JDK with `jar` and `keytool` available via `JAVA_HOME` or on the path.
Set `ANDROID_HOME` to the SDK. The package command uses NDK 27.1.12297006 by
default. Set `ANDROID_NDK_HOME` to use another NDK installation. On Windows,
run from a Visual Studio Developer PowerShell.

```sh
rustup target add aarch64-linux-android
cargo run --locked -p engine-cli -- package ../my-game --target android-arm64 --out ../my-game-android
adb install -r ../my-game-android/game.apk
adb shell am start -n dev.rgine.platformer/android.app.NativeActivity
```

Pass `templates/platformer-3d` as the project path to package the repository sample.
For x86-64 emulators, install Rust's `x86_64-linux-android` target and pass
`--target android-x64`. The command signs `game.apk` with a project-local debug
key. Keep `.rgine/android/debug.keystore` to install later builds over the same
app. Choose a unique application ID in `android/AndroidManifest.xml` when
shipping a derived game or installing it alongside the sample.

The APK contains the native library under `lib/<ABI>/`, the compiled archive
at `assets/game.pak` and any loose files under `assets/`. The packaged game
loads both archived and loose payloads from the APK, including the
compiled scene. The `triple_buffer` source notice is at
`assets/licenses/triple_buffer.txt`.
For an older platformer project, copy the current `android/AndroidManifest.xml`
and update its asset loader for APK assets before using the common command.

Hold **Left** or **Right** and tap **Jump** with another finger. **Pause** opens the menu. Tap **Resume** or **Restart level** to continue playing. Release the previous direction and touch it again after resume.

## Live development edits

Copy the editable files to a scratch directory and launch the desktop build with that directory.

```powershell
$dev = Join-Path $env:TEMP 'rgine-platformer-dev'
New-Item -ItemType Directory -Force $dev | Out-Null
Copy-Item templates/platformer-3d/assets/tuning.ron,templates/platformer-3d/assets/hud.xml,templates/platformer-3d/assets/ui.css $dev
cargo run --locked -p platformer-3d --features dev-reload -- --dev $dev
```

Edit `tuning.ron` for movement, jumps or gravity, `hud.xml` for the HUD layout, or `ui.css` for the stylesheet. The game reports applied edits and source errors in the terminal. With invalid files it keeps the last valid values. See the [Phase 4 verification](../../docs/phase-4-exit.md) for the desktop and Android route.

## Runtime archive

The build writes a version-one archive containing the compiled level, tuning,
HUD, pause and touch layouts, stylesheet, font and coin pickup sound. Each
entry uses its source asset's tracked `.meta` GUID. To export it and launch using only that file
for runtime assets, run:

~~~sh
cargo run --locked -p platformer-3d -- --export-pak platformer.pak
cargo run --locked -p platformer-3d -- --pak platformer.pak
~~~

An ordinary development launch uses the embedded copy. When an
external archive is requested, a missing asset reports the archive and GUID.
Keep the font's OFL license alongside distributions.

### Select additional files

Edit `package.ron` at the project root. For example, to ship translations and
an optional settings preset while omitting draft translations:

~~~ron
(
    include: ["locales", "presets/defaults.ron"],
    exclude: ["locales/drafts"],
)
~~~

Paths identify files or whole directories under `assets/`. Directories are
included recursively. Exclusions take precedence. Additional files ship as
their original bytes and are available through `Pak::get` using their sidecar
GUID. Commit the `.meta` files generated on first inclusion. The build skips
sidecars and symlinks encountered during directory traversal. Use a specific
asset path or directory name for each rule. Use `"."` to select the whole asset directory.

The platformer still compiles its level and expands its prefabs. Excluding
required runtime content fails the build with the asset path. The coin cue is
optional. Missing or invalid audio reports its asset GUID and play continues.
Desktop builds can omit `touch.xml`, which Android requires. Empty rules retain the original
asset list. The same selection applies to the embedded and exported archive.

## Desktop packages

From a Windows engine checkout with the MSVC toolchain:

~~~powershell
cargo run --locked -p engine-cli -- package ../my-game --target windows-x64 --out ../my-game-dist
~~~

From an x86-64 Linux checkout with Rust's `x86_64-unknown-linux-gnu` target and
a native C linker:

~~~sh
cargo run --locked -p engine-cli -- package ../my-game --target linux-x64 --out ../my-game-dist
~~~

From a macOS checkout with Xcode Command Line Tools, use the Rust target for
the destination Mac. Apple Silicon uses `aarch64-apple-darwin` and Intel uses
`x86_64-apple-darwin`.

~~~sh
cargo run --locked -p engine-cli -- package ../my-game --target macos-arm64 --out ../my-game-arm64
cargo run --locked -p engine-cli -- package ../my-game --target macos-x64 --out ../my-game-x64
~~~

The command builds the project's Cargo binary in release mode and publishes a
new output directory. Use an unused output path for each build. The directory
contains the executable, `game.pak` and the loose files declared in `package.ron`.
The `licenses/triple_buffer.txt` notice identifies the source for the version
resolved by Cargo. If your project patches the crate, include its corresponding
source notice by mapping your notice to that destination in `package.ron`.
The platformer's executable is `platformer-3d.exe` on Windows and `platformer-3d`
on Linux and macOS. Move or copy the entire distribution directory together.
Start the executable from any working directory. Linux requires a compatible
glibc, a graphical session, a graphics driver and the ALSA runtime. An X11
session also needs `libxkbcommon-x11.so.0`, provided by `libxkbcommon-x11-0` on
Debian and Ubuntu. Run `platformer-3d` from the distribution directory:

~~~sh
./my-game-dist/platformer-3d
~~~

The executable resolves its installation from its own path. For example:

~~~ron
(
    include: ["locales"],
    loose: {
        "tuning.ron": "config/balance.ron",
        "fonts/ABeeZee-OFL.txt": "licenses/font.txt",
    },
    exclude: ["locales/drafts"],
)
~~~

Exclusion takes precedence over loose delivery, which takes precedence over
archive inclusion. Each loose mapping selects one file. Destination paths are
relative to the distribution root and must be unique. The template copies
ordinary files verbatim and emits the compiled scene when the level is loose.
Edit `config/balance.ron` and restart the game to apply new gameplay tuning.
Alternatively, pass `--tuning <file>` to select operator-supplied rules. A
project that excludes its tuning file can start with that argument.

The package command uses the project's Cargo dependencies and its default-run
binary (or the package name) on desktop. On Android, it builds the library as a
`cdylib`; the NativeActivity library name in the manifest must match this library.
The project build script emits
`OUT_DIR/package-layout.ron`, a RON list of (destination, payload) path pairs.
Payloads are relative to `OUT_DIR`. This contract lets other games choose their
own build and import steps. Templates generated before this contract need an
updated build script and runtime entry point to produce relocatable packages.

### Optional configs and saves

New projects receive a stable `game_id` in `project.ron`. Keep that ID when
renaming or updating the game. An existing project can add a string ID to
enable per-user storage. The engine reads bytes and leaves formats, defaults,
merge order and version migrations to the game.

~~~rust
use engine_app::game_files::{ConfigSource, GameFiles};
use std::path::Path;

fn save_checkpoint(files: &GameFiles, encoded: &[u8]) -> std::io::Result<()> {
    files.write_slot(Path::new("campaign/slot-1"), encoded)
}

fn read_controls(files: &GameFiles) -> std::io::Result<Vec<u8>> {
    Ok(files.read(ConfigSource::User(Path::new("input/controls.ron")))?.into_owned())
}
~~~

Use `Archive` for a mounted archive and GUID, `Installed` for a path relative
to the installation, and `Explicit` for a path supplied by the caller. Missing
files return an I/O error that the game can handle according to its policy.
`write_config` and `write_slot` create their directories on demand and publish
a complete file by atomic replacement. `read_slot` returns its stored bytes.
On Windows the roots are `%LOCALAPPDATA%/game-<id>/{config,saves}`. Linux
uses the respective XDG config and data roots, macOS uses Application Support,
and Android uses the activity's internal files directory.
