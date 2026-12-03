# Phase 6 package verification

## Linux editor Play

The December 3 run used Debian 13 x86-64, Rust 1.100.0, Xvfb and Vulkan
llvmpipe (LLVM 19.1.7) with classic bindings. The launcher created a
3D Platformer project in a directory containing spaces. After building
the development executable, the launcher selected editor 0.1.0 and
reopened the project from its saved list.

Build the editor and launcher, then use that engine checkout to create the
project. Close the editor, build the game, and reopen it from the launcher.

```sh
cargo build --locked -p engine-launcher -p engine-editor
export RGINE_LAUNCHER_HOME="$(mktemp -d)"
cargo run --locked -p engine-launcher -- new "../Phase 6 Platformer" --engine . --template platformer-3d
cargo build --manifest-path "../Phase 6 Platformer/Cargo.toml"
cargo run --locked -p engine-launcher -- reopen 1
```

Press Play, hold Right until the first coin disappears, and check that the
HUD reads `1 / 4`. Stop and repeat. Both sessions began at `0 / 4` and
reached `1 / 4`. Each session produced one 0.140-second above-threshold
signal in the 48 kHz ALSA PCM capture. The signal peak matched the peak
in `coin.wav`. The game window closed and the audio stream ended after
each Stop.

## Linux x64 package

Build from the same launcher project and start the release executable from
an independent working directory.

```sh
cargo run --locked -p engine-cli -- package "../Phase 6 Platformer" --target linux-x64 --out ../linux-package
mv ../linux-package "../relocated application"
package_dir="$(cd "../relocated application" && pwd)"
cd "$(mktemp -d)"
"$package_dir/platformer-3d"
```

The package contained the ELF executable, `game.pak` and the two license
notices. Two invocations produced identical archives with SHA-256
`f54834cb5df6a074b4a40929687a28fc1512bd9caee1862980424cb2e1340a2b`.
After relocation the game opened on Vulkan, the HUD reached `1 / 4` and the
PCM capture contained one signal with the same duration and peak as in Play.
The executable exited successfully when the window closed.

An explicit path to a missing archive failed with that path in the error.
With a copy of the archive containing every entry except `coin.wav`, the
game reported the missing asset GUID `75d0caf5-dcb2-4b75-bd6a-b7fdc7e867ad`
and the first coin still advanced the HUD to `1 / 4`.

The Linux audio checks used a virtual ALSA PCM output.

## Windows x64 and Android packages

The December 4 run created `Phase 6 Platformer` in the launcher, which
opened editor 0.1.0 for the project's engine requirement `0.1`. The same
project and lockfile produced the three packages from the Phase 6 engine
checkout at `2f1f4f2` with Rust 1.100.0.

```powershell
cargo run --locked -p engine-launcher -- new "../Phase 6 Platformer" --engine . --template platformer-3d
cargo generate-lockfile --manifest-path "../Phase 6 Platformer/Cargo.toml"
cargo run --locked -p engine-cli -- package "../Phase 6 Platformer" --target windows-x64 --out ../windows-x64
cargo run --locked -p engine-cli -- package "../Phase 6 Platformer" --target android-x64 --out ../android-x64
cargo run --locked -p engine-cli -- package "../Phase 6 Platformer" --target android-arm64 --out ../android-arm64
```

On Windows 11 the game rendered on DX12 with an RTX 3060 after the whole
distribution was moved to another directory and launched from a separate
working directory. Holding D collected the first coin and the HUD reached
`1 / 4`. A 48 kHz WASAPI loopback capture matched the resampled `coin.wav`
with a normalized correlation of 0.9771. Closing the game returned exit
code zero.

Android Build Tools 35.0.0 verified both APKs with v2 and v3 signatures.
Each APK contained `assets/game.pak`, both license notices, and the native
library under its matching ABI. On a clean Android 35 x86-64 AVD, the x64
APK installed and opened `dev.rgine.platformer/android.app.NativeActivity`.
Holding the Right touch button collected the first coin. Pause and Resume
worked by touch, with `1 / 4` preserved. AAudio started a 48 kHz stereo
output stream. An internal audio capture with scrcpy matched `coin.wav`
with normalized correlation 1.0000. [scrcpy audio capture](https://github.com/Genymobile/scrcpy/blob/master/doc/audio.md)

```sh
adb install ../android-x64/game.apk
adb shell am start -W -n dev.rgine.platformer/android.app.NativeActivity
```

The arm64 APK subsequently installed with `adb install -r --abi arm64-v8a`
on the same AVD. Android reported `arm64-v8a` as the primary ABI and used
`libndk_translation.so`. The arm64 game opened the level, reached `1 / 4`
with touch input and produced the same 48 kHz cue match in the internal
capture. This run used Android's ABI translation on the x86-64 host.

Windows and both APKs carried the same `game.pak` SHA-256 as the Linux
package, `f54834cb5df6a074b4a40929687a28fc1512bd9caee1862980424cb2e1340a2b`.

## macOS packages

Each macOS runner uses the same project generator through `engine-cli new`,
with the local engine checkout and a path containing spaces. The workflow
checks the Mach-O architecture and executable permissions, then moves the
package and launches the game with a separate working directory. It retains
the compressed distribution, package hashes, project manifest, lockfile and
launch log. [macOS package run](https://github.com/Manshooo/rgine/actions/runs/47203080446)

Both relocated packages rendered on Metal using the Apple Paravirtual
device. Apple Silicon presented a 1024 × 640 frame in bindless mode. Intel
presented a 1040 × 640 frame in classic mode. Both archives matched the
Windows, Linux and Android hash above. This macOS run covered startup and
frame presentation. Coin audio was captured on Windows, Linux and Android.

[Package matrix](https://github.com/Manshooo/rgine/issues/106)
