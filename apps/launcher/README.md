# Local project launcher

Build the launcher alongside the editor in the engine checkout. From the repository root:

~~~sh
cargo build --locked -p engine-launcher -p engine-editor
cargo run --locked -p engine-launcher -- new --engine .
~~~

At the prompt, enter the new project directory, including its name. Absolute paths
and paths relative to the current directory are supported. Enter paths with spaces
without surrounding quotes. For scripts, pass the destination explicitly with
`new ../my-game --engine .`.

The terminal launcher creates the standalone platformer using the same template generator as
`engine-cli new`, remembers the project, then opens its `project.ron` in the sibling
`engine-editor` executable. Close the editor to return to the terminal.
The generated manifest currently opens an empty editor document. The standalone game
loads its level from `assets/level.scene.ron`.

~~~sh
cargo run --locked -p engine-launcher -- list
cargo run --locked -p engine-launcher -- reopen 1
cargo run --locked -p engine-launcher -- open ../another-existing-project
~~~

Numbers follow registration order. Opening a project again preserves its files and list number.
Projects remain listed if the editor executable is missing. Build the editor and retry
`reopen`, or set `RGINE_EDITOR` to the path of an existing editor executable.

The launcher creates its per-user directory on first start. Both the launcher and
`engine-cli new platformer-3d [<directory>] --engine .` register projects in the
same list. Each entry points to the project directory. Its `project.ron` contains
the project name, manifest schema version, and engine version.

The list lives in `rgine/launcher/projects.ron` under `LOCALAPPDATA` on Windows or
`XDG_DATA_HOME` (default `~/.local/share`) on Unix. Set `RGINE_LAUNCHER_HOME` to use a
different launcher state directory.
