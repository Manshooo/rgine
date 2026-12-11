# rgine project launcher

## Use an installed SDK

Extract the Windows x64 SDK and open `bin/engine-launcher.exe`. Choose
**New project**, then **Empty Project** or **3D Platformer**. Enter a new project
directory outside the SDK. Rust is needed for building and packaging the game.
The launcher and editor can open projects before the toolchain is installed.

For the platformer, install stable Rust with rustup, and install the MSVC
x64 build tools and Windows SDK through Visual Studio Build Tools. Restart
the launcher after installing the toolchain. In the editor, **Play** builds
and runs the game. Use **Systems → Development tools → Package game** and enter a new
output directory to build a Windows x64 distribution.

Keep `project.ron`, `Cargo.toml`, and `Cargo.lock` in version control.
The launcher records the installation directory for each exact SDK version
under `sdks.ron` in its per-user state directory. After moving the SDK or
copying the game to another computer, open the project from the matching SDK
or enter the SDK directory when prompted. For scripts, the equivalent is
`engine-launcher select-sdk <project-directory> <sdk-directory>`.

The installed CLI also accepts `new <template> [<directory>]` and
`build <project-directory>`. It uses the recorded SDK to run Cargo with the
bundled sources and the project's lockfile. `package` uses the same binding.

### Prepare an unpacked SDK for testing

Stage the tracked workspace files and notices from a single revision in an
empty directory. Build `engine-launcher`, `engine-editor` and `engine-cli`
from that revision and copy them to the staging directory's `bin/`. Run
`bin/engine-cli prepare-sdk <staging-directory> <full-git-revision>` to resolve
the template lockfiles and write `sdk.ron`. The result can be moved or extracted
to a different path before testing. This command runs Cargo while preparing
the SDK so project creation can copy the resolved lockfiles.

## Use a source checkout

Build the launcher alongside the editor in the engine checkout. From the repository root:

~~~sh
cargo build --locked -p engine-launcher -p engine-editor
cargo run --locked -p engine-launcher -- new --engine .
~~~

Choose **Empty Project** or **3D Platformer**, then enter the new project
directory, including its name. Absolute paths
and paths relative to the current directory are supported. Enter paths with spaces
without surrounding quotes. For scripts, pass both values with
`new ../my-game --engine . --template empty` or use `--template platformer-3d`.
An explicit destination without a template keeps the platformer default.

The terminal launcher shares its template generator with `engine-cli new`.
It remembers the project and opens its `project.ron` with the editor built
in the selected checkout. Close the editor to return to the terminal.
Empty Project opens a blank scene from `assets/level.scene.ron` for editing.
The platformer loads its own level from `assets/level.scene.ron`. Run
`cargo build` in the generated project directory, then use **Play** in the
editor to start the debug executable and **Stop** to close it. If you use a
custom Cargo target directory, update **Systems → Project launch** with the
executable path.

~~~sh
cargo run --locked -p engine-launcher -- list
cargo run --locked -p engine-launcher -- reopen 1
cargo run --locked -p engine-launcher -- open ../another-existing-project
~~~

Numbers follow registration order. Opening a project again preserves its files and list number.
Projects remain listed if the editor executable is missing. Build the selected editor and retry `reopen`, or choose another installation.

The launcher creates its per-user directory on first start. Both the launcher and
`engine-cli new <empty|platformer-3d> [<directory>] --engine .` register projects in the
same list. Each entry points to the project directory. Its `project.ron` contains
the project name, manifest schema version, and engine version.

The list lives in `rgine/launcher/projects.ron` under `LOCALAPPDATA` on Windows or
`XDG_DATA_HOME` (default `~/.local/share`) on Unix. Set `RGINE_LAUNCHER_HOME` to use a
different launcher state directory.

## Choose an installed editor

From the engine checkout, select a compatible local editor executable for an existing
project, then launch the project again:

~~~sh
cargo run --locked -p engine-launcher -- select-engine ../my-game ../rgine-0.1.2/target/release/engine-editor
cargo run --locked -p engine-launcher -- open ../my-game
~~~

On Windows, include the executable's `.exe` extension. The launcher stores the
selection in the user's `engines.ron`, keyed by the project's absolute manifest
path. It queries the executable's version on selection and again before launch.
A project requesting `0.1` accepts stable `0.1.x` editors. A full version such as
`0.1.2` requires that exact version. A failed selection preserves the previous one.

By default, `new --engine` selects the checkout's `target/debug` or `target/release`
editor according to the launcher build profile. For custom build directories, use
`select-engine` with the executable path. For projects without a saved selection,
the launcher uses `RGINE_EDITOR` if set, otherwise its sibling editor. Setting
`RGINE_EDITOR` during creation uses that fallback. Editor selection leaves the
project's Cargo dependencies and requested engine version intact.
