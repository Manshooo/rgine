# ADR 0054. Project settings and linked plugins

- Status: Accepted
- Date: 2026-12-13
- Issue: [#226](https://github.com/Manshooo/rgine/issues/226)
- Builds on [ADR 0045](0045-engine-extension-points.md) and [ADR 0048](0048-installed-sdk.md)

## Context

The launcher checks engine compatibility, the CLI resolves the SDK and the
editor reads its own section of `project.ron`. The platformer currently calls
`app.add_plugin(audio::CoinAudio(&pak))` directly. The editor needs to offer
the choices available in a particular build without loading game code into
its process. The game must reach the same decision after relocation.

## Manifest and ownership

Use a small shared `engine-project` crate for discovery, versioned RON types,
validation and resolution. It depends on neither the editor nor the game.
Keep discovery, source-preserving edits and build paths on the tools side.
The game consumes the runtime types and checks its own registrations.
Package the crate with the SDK.

This is the v1 manifest of an SDK-generated Windows platformer, with compact
formatting. The SDK binding and generated game ID belong to this project.

```ron
(
    schema_version: 1,
    name: "Coin Run",
    engine_version: "0.1.11",
    sdk: true,
    game_id: "13c852c5-9521-4c97-aba7-c587e347d430",
    editor: (
        scene: None,
        play: Some((executable: "target/debug/platformer-3d", standalone: true)),
        tools: {
            "build": (executable: "{sdk-cli}", args: ["build", "."]),
            "package": (executable: "{sdk-cli}", args: ["package", ".", "--target", "windows-x64", "--out", "{output}"]),
        },
    ),
)
```

Migration changes the filename and schema version only for this manifest.
Here is the resulting v2 `project.settings.ron` **after** the developer builds
in a recording provider and selects it for a test. The small fixture DLL is
a dependency of that build. Migration never invents a provider or a DLL.

```ron
(
    schema_version: 2,
    name: "Coin Run",
    engine_version: "0.1.11",
    sdk: true,
    game_id: "13c852c5-9521-4c97-aba7-c587e347d430",
    editor: (
        scene: None,
        play: Some((executable: "target/debug/platformer-3d", standalone: true)),
        tools: {
            "build": (executable: "{sdk-cli}", args: ["build", "."]),
            "package": (executable: "{sdk-cli}", args: ["package", ".", "--target", "windows-x64", "--out", "{output}"]),
        },
    ),
    plugins: [
        (id: "rgine.kira", enabled: true),
        (id: "example.recorder", enabled: true, options: {"channel": "pickup"}),
    ],
    subsystems: {"audio": "example.recorder"},
    native: [
        (plugin: "example.recorder", target: "windows-x64", source: "runtime/windows-x64/probe.dll"),
    ],
)
```

The SDK version above illustrates identity preservation. A v1-only SDK
cannot read v2. Offer migration only with tools that understand v2 and
report an incompatible binding before opening the copy. An SDK upgrade
requires a separate explicit choice. Never silently rebind a project.

| Owner | Contract |
| --- | --- |
| Engine | `schema_version`, `name`, `engine_version`, optional `sdk` (default false), optional `game_id`, `editor`, ordered `plugins`, exclusive `subsystems` and target-specific `native` declarations. Omitted plugin settings preserve game defaults. |
| Project | Initial scene, component defaults, commands, plugin choices and project extensions. Preserve unedited fields, including unknown project sections. |
| Plugin | Stable ID, option keys, types, defaults, constraints and translation into its Rust config. Keep option names stable across compatible versions. |
| Package builder | [Package rules](../../templates/platformer-3d/package.ron) govern asset inclusion, exclusion and loose destinations. Native imports have their own staging rules. Reject destination collisions across both. |
| Machine and player | SDK installation paths and recent projects stay local. User preferences, saves and game balance files retain their own ownership under [ADR 0044](0044-game-configuration-and-saves.md). |

For a source example, [Turn puzzle](../../apps/editor/projects/puzzle/project.ron)
requests the `0.1` series. Preserve `level.scene.ron`, the `Number(45.0)`
default for `Tile.degrees`, the Play executable and `["puzzle"]` arguments, both build
and profile commands and the `{snapshot}` placeholder. Omitted `standalone`
means false. Neither an SDK binding nor a game ID is synthesized. The
[empty template](../../templates/empty/project.ron) needs no editor section.

## Discovery, edits and migration

1. Directory and explicit manifest inputs resolve to the same project root.
   For a scene, use the nearest enclosing directory with either filename.
   Stop on an invalid or ambiguous root. Never fall through to a parent.
   If both names exist, report both paths even for an explicit file and
   ask the user to move one aside. Recent entries identify the directory.
2. Read `project.ron` as v1 and `project.settings.ron` as v2. Reject mismatched
   names and versions, duplicate keys and unsupported versions with path
   and field. Source projects may request an exact version or a stable
   major/minor series. SDK projects require an exact full version. Validate
   any supplied game ID against the existing per-user storage rules.
3. Keep v1 readable and editable in its existing fields. New projects use v2.
   Offer migration for plugin edits. Validate a candidate before replacing
   the original file atomically. Preserve untouched RON spans. Refuse stale
   edits if the file changed on disk. Cancellation writes nothing.
4. Run `engine-cli migrate <source> <new-directory>`. Validate before publishing,
   reject existing destinations and overlapping paths, and stage a sibling
   of the destination. Count a manifest conversion as work even with no
   scene changes. Run existing scene and prefab migrations in the copy.
   Keep unrelated assets byte-identical. Publish one v2 manifest and no v1
   manifest by renaming the completed directory. On failure discard staging
   and retry from the untouched source.
5. An up-to-date v2 project with current scenes succeeds without creating
   another copy. Retain v1 fixtures and round-trip tests for both templates
   and the source example under [ADR 0005](0005-compatibility-policy.md).

## Registration and startup

The game owns a registration table of linked factories. Generate a versioned
provider catalog alongside each target executable from the same declarations
and Cargo feature selection. Include the target, executable identity, ordered
default registrations, IDs, option schemas, exclusive subsystem and default
provider where applicable, and required native filenames. Check the catalog
against the built artifact. If it is missing or stale, keep the project
editable and request a build before offering new choices or launching with
explicit plugin settings. Legacy games with no declarations keep their
current startup. The editor reads metadata only.

IDs are case-sensitive, stable lowercase ASCII names such as `example.recorder`
and `audio`. Use letters, digits, dots, hyphens and underscores, with a letter
first. Persist IDs independently of labels, Rust type names and crate versions.
IDs cannot be reused for incompatible contracts. A changed option type needs
an explicit migration or a new ID. The first option schema covers booleans,
finite numbers, strings and enumerated strings. Validate in the tools and
again in the typed factory before installation.

1. With no `plugins` field, start from the game's ordered defaults. An
   explicit list replaces that order. Each entry defaults to enabled and
   omitted options take provider defaults. Disabled entries retain their
   settings and never start. Reject duplicate IDs, unknown enabled plugins,
   invalid options and unsatisfied declared dependencies before starting
   any plugin. Preserve unavailable disabled entries for another build.
2. Install all enabled additive plugins. For each exclusive subsystem choose
   exactly one eligible provider. An explicit selection must be enabled,
   linked and registered for that subsystem. Otherwise use the declared
   default when eligible. Selecting a provider in the editor enables it and
   updates the subsystem choice in one edit. Reject ambiguous defaults,
   conflicting selections, missing required providers and unsupported
   subsystem IDs. Report the
   field, offending ID and eligible choices. Never silently substitute a
   provider for an explicit selection. ECS selection remains deferred.
3. Validate the complete plan, including dependency order, before calling
   [`App::add_plugin`](../../crates/app/src/lib.rs). Its `build` call is
   immediate. Install each selected factory once in list order. Do not
   initialize an unselected audio output. Keep resources session-local.
   On startup failure, release acquired resources and identify the failed
   provider. Normal shutdown stops voices and releases handles. Editor Stop
   can terminate the process without running destructors.

## Native files, Play and packaging

Match `native` entries by target, plugin and basename against the catalog's
required imports, including declared transitive DLLs. Ignore entries for
other targets and providers absent from this build. For Windows x64,
restrict sources to regular files inside the project after canonicalization.
Copy the basename
beside the actual game executable before Play and into the package beside
the game, outside `game.pak`. Check architecture and case-insensitive filename
collisions. Reject missing imports, escapes or conflicts with the plugin ID,
target and file before launch or publication. Refresh changed files and
avoid using stale outputs as evidence that an input exists.

Direct imports must be available before the OS starts the game, even if the
provider is disabled. A build without those imports omits their files.
Explicit runtime loading would require a separate adapter. General Rust
DLL discovery and code hot reload are outside this contract.

Use the same resolver to emit a versioned runtime RON file with game ID,
ordered selected IDs, resolved options and subsystem choices. Omit editor
commands, SDK paths and DLL source paths. Play passes a private file path
in the child environment (`RGINE_PLAY_SETTINGS`), preserving the snapshot
argument and [standalone mode](0047-standalone-play.md). A packaged build
reads `game.settings.ron` beside its executable. Restrict the environment
override to development launches. Write settings on each package invocation
so that a selection change needs no recompilation. Reject mismatched settings
or providers before installation. A new selection or option applies on the next Play
or repackaging. Changing linked code, Cargo features or imports requires a
rebuild and restart. Existing sessions keep their current settings.

## Verification

Collect one coin. With default settings `CoinPickups` reaches the stock
Kira handler once. With the recording provider the same event records one
`pickup` and the fixture DLL returns its expected value without opening
Kira. Compare IDs, options and counts in Play and in a relocated package
with no development DLL on PATH. Stop and reopen Play to check fresh state.
Exercise missing providers and files before startup in
[#232](https://github.com/Manshooo/rgine/issues/232) and
[#260](https://github.com/Manshooo/rgine/issues/260).

[Post-MVP 8.1](https://github.com/Manshooo/rgine/milestone/24) repeats the
route with real byProd events, banks and `byProd.dll`. Keep the default
Kira build independent of the SDK.
