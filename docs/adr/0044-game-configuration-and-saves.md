# ADR 0044: Project-defined configuration files and optional saves

- Status: Accepted
- Date: 2026-12-03
- Related packaging issue: [#104](https://github.com/Manshooo/rgine/issues/104)

## Context

A game may ship editable balance tables, start two servers from one installation
with different match rules, or remember a player's controls. Each file has a
different owner and lifetime. A game may also run entirely from packaged assets
without writing anything to the player's profile.

## Decision

The project chooses how many configuration files to use, including zero. For
each file, the engine provides access to a resource in a mounted archive, a
file relative to the installation, a location in the game's user directory,
or a path explicitly supplied at launch. The project defines the format, schema,
meaning, requiredness, validation and reload behavior. When it combines sources,
it defines their order and merge semantics. An external file may be the sole
authority for gameplay rules.

For example, a game can ship an editable `balance.ron` beside its executable,
take a tournament's `rules.ron` from a command-line argument and write
`controls.ron` only when a player saves a new binding. Another game can read
defaults from its archive and apply individual player overrides on top. These
filenames and policies are examples.

The package author chooses one disposition for each input file:

| Disposition | Result in the distribution |
| --- | --- |
| Archive | Store the runtime payload in the game's `.pak`. |
| Loose file | Copy the file to a project-chosen relative path in the distribution so it can be edited independently of the archive. |
| Exclude | Omit the file from the distribution. |

Packaging and runtime loading are independent. For example, a server can require
an operator-supplied rules file even when the package omits it. The archive format
is described in [ADR 0043](0043-runtime-asset-archives.md).

For games using per-user storage, a stable `game_id` in `project.ron` identifies
the game across renames, installation moves and updates. The platform resolves
the appropriate user directories. Opening or listing a game must not create
settings or save directories as a side effect. Create them when the project
first writes the corresponding data.

Saves are optional and independent of settings. The engine provides slot reads
and atomic replacement of a saved slot so an interrupted write preserves the
previous save. The game chooses its slots, save points, contents, schema versions
and migrations.

## Implementation status

The Windows x64 package command stages the executable, archive and loose files
from a project build. The template uses the same mappings to open its resources
after relocation. See the [package command and example](../../templates/platformer-3d/README.md#windows-package).

Projects can use `engine_app::game_files::{GameFiles, ConfigSource}` to read
arbitrary configurations and atomically replace per-user config files and save
slots. New projects receive a stable game ID. Existing projects can add an ID
before opting into per-user storage. The project owns CLI options, parsing,
merging, validation, reload triggers and save migrations.

The Windows x64 smoke run on 2026-12-03 used a newly generated project with
`tuning.ron` mapped to `settings/balance.ron`. The distribution ran from a
temporary directory with only system directories on PATH. Invalid loose tuning
failed validation, and `--tuning rules.ron` opened the level using a separate
valid file. Neither launch created a game profile. A second package build with
a loose destination of `game.pak` failed during staging and left no distribution.
This exercise used the development Windows host.
