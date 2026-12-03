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

Cargo resolves the platform and coin prefabs from `assets/level.scene.ron` during the build. The executable embeds the compiled scene, the XML/CSS interface and the [ABeeZee font](assets/fonts/ABeeZee-OFL.txt). The HUD, pause menu and gameplay input use the same paths in the desktop game and the fixed-step tests.

```sh
cargo test --locked -p platformer-3d
```

## Android

The APK requires Android 8.0 (API 26) or later for the AAudio output used by Kira.

Use Android SDK Platform 35, Build Tools 35.0.0, the NDK, Python 3.9 or newer, and a JDK with `keytool` on the path. Set `ANDROID_HOME` to the SDK. The package script uses NDK 27.1.12297006 by default and accepts `--ndk` or `ANDROID_NDK_HOME` for a different installation. On Windows, run it from a Visual Studio Developer PowerShell.

```sh
rustup target add aarch64-linux-android
python templates/platformer-3d/android/package.py arm64-v8a
adb install -r target/platformer-android/platformer-arm64-v8a.apk
adb shell am start -n dev.rgine.platformer/android.app.NativeActivity
```

Use the `x86_64-linux-android` Rust target and `x86_64` package argument for an x86-64 emulator. The script prints the APK path and signs it with a local debug key.
The APK includes the `triple_buffer` source notice at `assets/licenses/triple_buffer.txt`.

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

An ordinary launch uses the embedded copy, including on Android. When an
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

The command builds the project's Cargo binary in release mode and publishes a
new output directory. Use an unused output path for each build. The directory
contains the executable, `game.pak` and the loose files declared in `package.ron`.
The `licenses/triple_buffer.txt` notice identifies the source for the version
resolved by Cargo. If your project patches the crate, include its corresponding
source notice by mapping your notice to that destination in `package.ron`.
The platformer's executable is `platformer-3d.exe` on Windows and `platformer-3d`
on Linux. Move or copy the entire distribution directory together. Start the
executable from any working directory. On a Linux machine with a compatible
glibc, a graphical session and a supported graphics driver, run:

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
binary (or the package name). The project build script emits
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
