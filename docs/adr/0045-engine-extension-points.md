# ADR 0045: Engine extension points and plugins

- Status: Accepted
- Date: 2026-12-03
- Accepted settings contract: [ADR 0054](0054-project-settings-and-linked-plugins.md)

## Context

Projects should be able to extend engine behavior and choose implementations
of engine subsystems from their own crates. The engine ships defaults so a
new project can run with the standard configuration. Audio is the first case
in Phase 6. A game can ship byProd while the platformer uses the audio
implementation provided by rgine.

## Decision

In rgine 0.1, a runtime plugin is a Rust library linked into the game. The
project's Cargo manifest and lockfile select its version. The project's
startup code assembles the game and registers runtime extensions through
`App::add_plugin`. The existing `Plugin::build` registers systems, components
and resources in the order chosen by the game. Compiled code changes take
effect after a rebuild and restart under [ADR 0006](0006-no-code-hot-reloading.md).

Subsystems expose extension points suited to their work. Some are additive,
such as registering an importer, a scene component or a render pass. Where
a project needs to select a backend, the owning engine crate defines the
public interface and the project selects the implementation before that
subsystem starts. The platform, renderer, physics and audio follow the
[backend API rules](../ARCHITECTURE.md#backend-api-rules). For example, adding
a post-processing pass extends the renderer. Selecting another rendering
backend changes the implementation behind the rendering interface.

The target is project-level composition through public APIs, using an
unmodified engine dependency. Introduce a public extension point when a
project or a shipped template has a concrete case for it. The core types,
ECS rules and asset and scene formats give plugins a shared foundation. Their
public behavior follows [ADR 0005](0005-compatibility-policy.md). Projects can
add behavior at the published boundaries, and the engine can evolve its
internal implementation behind those boundaries.

For audio, a project can use the standard implementation provided by
`engine-audio` or install an audio plugin that owns its output. The plugin can
also expose project-specific APIs. A byProd integration owns its event paths
and sound banks. A gameplay event such as collecting a coin can drive either
implementation through the selected plugin's event handler.

The game uses the same plugin registration when launched from the editor and
when started as a packaged build. Under [ADR 0041](0041-project-editor-contract.md),
the editor launches the native game as a separate process. Plugin resources
belong to that game session. An audio plugin stops its voices and releases
its resources on normal shutdown. The editor's Stop ends the game process,
and the next Play starts with a fresh session. The editor gets authoring
metadata from the project manifest, which also configures
[external development tools](../../apps/editor/README.md).

Game projects declare their plugin data and native runtime files in their
package layout for each supported target. A plugin linked into the game is
trusted project code and has the same permissions as the game executable.

## Direction after 0.1

`project.settings.ron` is the proposed name for the project manifest itself.
It declares project-wide engine settings, including enabled plugins, their
configuration and the implementations selected for engine subsystems. The
project editor reads and edits that same manifest. It should be able to
select an ECS implementation once the engine defines the shared ECS behavior
that scenes and systems depend on. Migration from the current `project.ron`
and registration of linked providers are tracked in
[#226](https://github.com/Manshooo/rgine/issues/226).

### Native runtime dependencies

[Post-MVP 8](https://github.com/Manshooo/rgine/milestone/17) covers DLLs used
by linked Rust plugins. The Windows loader resolves direct imports before
the game can read its settings. The build determines which files must be
present and the settings determine which provider starts. Verify staging
with a small test library in [#260](https://github.com/Manshooo/rgine/issues/260).
Loading arbitrary Rust plugins from DLLs or replacing code during Play
remains outside this work.

[Post-MVP 8.1](https://github.com/Manshooo/rgine/milestone/24) exercises that
contract with the [byProd bindings](https://github.com/MadrigalGames/byProdResources/pull/4).
With direct imports, the combined game needs `byProd.dll` even when Kira
is selected. The default Kira-only build has no such dependency.

## First verification

Use the stock audio plugin to play a single cue on coin collection in the
platformer. Verify it from project assets in Play and from the archive in a
packaged build. Stop and restart Play to check that playback state belongs to
one session. In a test build, register a project-supplied implementation and
verify that it receives the cue without opening the stock audio output.
