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

The audio checks used a virtual ALSA PCM output. Windows package audio,
macOS packaging and launch, and Android installation and touch input still
need target-platform evidence. The previous Windows graphics and Android
APK signature checks are recorded in [project status](../PROJECT_STATUS.md#phase-6).
[Package matrix](https://github.com/Manshooo/rgine/issues/106)
