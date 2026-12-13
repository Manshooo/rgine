# Roadmap

Each phase measures its iteration budgets on the reference machine and checks them for regressions.

## Iteration budgets

Iteration time is the primary product metric of the engine, not a side effect of it. Unmeasured, it degrades silently - this is how both Unity and Unreal arrived at their current numbers. The thresholds matter less than the fact that a threshold exists and fails the build.

| Action | Budget |
| --- | --- |
| Inspector edit reflected in the viewport | < 16 ms |
| Shader edit recompiled and visible | < 1 s |
| Asset changed on disk, hot reloaded in a running game | < 2 s |
| Enter play mode from the editor | < 2 s |
| Incremental rebuild of the gameplay crate | < 10 s |
| Cold editor start on an empty project | < 3 s |
| Re-import of a typical glTF asset, cache hit | < 100 ms |

## Phase 0. Foundation
Workspace, tooling, CI, licenses, ADR process, core/platform skeleton.

**Exit**: пустое окно запускается, workspace проходит check/test.

## Phase 1. ECS + App Loop
Archetype storage, World/Query/Commands, stages, change detection, fixed timestep, Plugin API.

Also in this phase, because retrofitting each of these is a breaking migration:

- type registry and reflection derive (ADR 0003) - required before the first serialized type exists;
- sparse storage for marker and frequently toggled components, selected per component type;
- entity relationships as a first-class concept, with the parent/child hierarchy built on top of them;
- required components, replacing ad-hoc bundles;
- component add/remove hooks, so render and physics register objects without a separate synchronization system;
- deterministic input record and replay, on top of the deterministic system order.

**Exit**: 1000 entities update benchmark + deterministic test. Recorded input replays to an identical world state.

## Phase 2. Render v1
wgpu device/surface, Render Graph, camera, PBR, shadows, skybox.

- render graph with transient resource aliasing and dead pass culling;
- an explicit shader variation budget: the axes of variation are enumerated, the combination count is capped, and exceeding the cap fails the build;
- full PSO collection in CI, so first-use compilation cannot reach a shipped build;
- a resource table abstraction with two implementations - bindless and classic bind groups - selected by adapter features, because bindless coverage in wgpu is uneven across backends.

Exit: primitive scene at stable 60 FPS on reference desktop, with no first-use pipeline hitch in a scripted camera pass.

The [Render v1 measurement protocol](render-v1-measurement.md) defines the reference run and the iteration budget.

## Phase 3. Assets + Scenes
GUID, .meta, import cache, glTF, KTX2, RON, migrations, prefabs, hot reload.

- import is a pure function; the cache key is a hash of (input bytes, import settings, importer version), which makes the cache shareable between machines and CI;
- stable node-local identifiers inside a scene, without which a text format is not actually mergeable;
- a merge driver shipped with the engine and exercised by a test;
- `Truth` and the change journal (ADR 0004), with `Truth -> World` compilation.

**Exit**: save/load round-trip, live scene reload, and a three-way merge of two divergent edits to one scene resolved without manual fixing.

The [Phase 3 acceptance report](phase-3-exit.md) records the local scenario, reload times and scripting review.

## Phase 4. Physics + Game UI
Rapier adapter, game-owned movement, interpolation, checkpoints, collectibles, mobile controls, game UI.

- data-driven behaviour: configs, curves, state machines and tuning values in RON with hot reload. This is the deliverable, not a script API;
- no scripting layer and no visual scripting (ADR 0007). Reassess against the trigger conditions recorded there at the end of Phase 3.

**Exit**: a running fixture on desktop and Android verifies fixed-step gameplay, mobile input, a live collectible counter and a pause menu. Gameplay data, UI layouts and styles can be reloaded without rebuilding or restarting the fixture. See the [platformer verification](phase-4-exit.md) for the route and live edits.

### Game UI

2D support covers the screen-space game interface. `engine-ui` keeps a tree of widgets built from XML layouts and styled with a documented subset of CSS. The authoring workflow follows [Valve Panorama](https://www.dota2.com/reborn/part2).

The [XML layout guide](game-ui-layout.md) documents widget declarations and panel reuse. The [stylesheet guide](game-ui-styles.md) defines selectors, cascade and computed style values.

- Layouts define reusable panels, labels, images and buttons. Styles define spacing, sizing, row and column layout, alignment, typography and interaction states. Layout adapts to the viewport and display scale.
- UI widgets bind to data published by the game. Named actions from the layout are dispatched as typed Rust events. For example, the HUD reads the coin count, and the pause menu emits a resume action.
- The game renders the UI over the 3D scene. UI handles pointer and touch input and keyboard focus. Input handled by a widget is kept out of gameplay controls.
- Layouts and styles are assets that reload during development. A failed reload reports the source error and keeps the last valid UI active.

### Frame profiler

Add an opt-in frame profiler at the end of Phase 4. Use Deflection Arena to validate it and reuse the capture format for the later [iteration budgets](https://github.com/Manshooo/rgine/issues/108) and [Arcanists two-colony measurements](https://github.com/Manshooo/rgine/issues/148).

1. Record CPU timings for input, fixed steps (including physics and catch-up), scene extraction, render preparation, buffer uploads, command encoding, queue submit, surface acquisition and present. Include redraw requests, present outcomes and intervals between successful presents so pacing can be diagnosed alongside workload.
2. Record GPU time per render graph pass where the adapter supports timestamp queries. Start with shadows and opaque rendering. Read results asynchronously and attach them to the original frame ID. Record unavailable or dropped GPU samples explicitly. [wgpu timestamp query example](https://wgpu.rs/doc/wgpu_examples/timestamp_queries/index.html)
3. Record per-pass draw calls, instances, triangles and pipeline or bind group changes. Record uploaded bytes and newly created pipelines per frame. Include the build profile, adapter, backend, binding mode, drawable size and present mode with each capture.
4. Export a bounded capture with named CPU and GPU ranges and a summary of median, p95 and p99 frame times. Use a trace viewer to inspect spikes and correlate the ranges and counters by frame ID. Collect samples in app and render and keep trace inspection in devtools.

The initial Windows DX12 test uses a fixed Deflection Arena replay at the same resolution and settings. Compare the original HUD, the same glyph geometry batched by material and the arena with text hidden. The original debug comparison went from 26 FPS with 599 objects to 60 FPS with 34 while hiding text. The batched case holds the glyph geometry constant while reducing draw submissions and per-object setup. The capture should show where the difference appears in CPU preparation and encoding, GPU pass time and presentation pacing. Measure profiler overhead in separate disabled, CPU-only and CPU plus GPU runs. See the [reference run](frame-profiler.md) for the commands and measurements.

### Signal Run v2 after Phase 4

Phase 4 passed its [desktop and Android checks](phase-4-exit.md) with the bundled platformer.
For the separate [v2 evaluation](https://github.com/Manshooo/rgine/milestone/21),
rebuild [Signal Run](https://github.com/Manshooo/signal-run) with two larger levels.
Give each level multiple platforming sections, collectibles and checkpoints.
Keep the original seven-platform, five-coin segment in the first level for
comparison with v1. Give the second level a distinct route of comparable scope.

Use fixed-step Rapier movement and interpolation, keyboard and touch input actions, and XML/CSS screens for the main menu, level selection, HUD, pause and results. Both levels can be selected from the menu. Players can restart a run or return to level selection from pause or results.

Play both levels on desktop and Android. Verify the menu flow, checkpoints, respawn, pause and finish, and measure frame pacing and the time for gameplay tuning and UI edits to appear in the running game. Record the game and engine revisions, the comparison with v1 and any gaps exposed by the migration. [Signal Run v2 evaluation plan](https://github.com/Manshooo/rgine/issues/180).

## Phase 5. Editor
Hierarchy, Inspector, Viewport, gizmos, selection, Asset Browser, Console, Undo/Redo, isolated Play World.

- undo is journal rewind over `Truth`, not a Command implementation per tool;
- the inspector is generated from the type registry, not hand-written per type;
- data validation with actionable messages: an object that fails to render reports why, naming the missing GUID.

**Exit**: level can be built/saved/reopened/played without editor logic leaking into runtime, and the `xtask` dependency check proves it.

## Phase 6. Launcher + Packaging + Audio
Project manager, engine version selection, package formats, .pak, and a standard audio backend.

Audio is the first use of the extension points in
[ADR 0045](adr/0045-engine-extension-points.md). The project can select its own
audio implementation through a plugin. [ADR 0046](adr/0046-kira-audio-backend.md)
selects Kira for the standard backend and sets Android API 26 as the minimum.

The package command supports archived assets, loose files and exclusions on
Windows, Linux, macOS and Android. Desktop installations keep loose files editable.
The accepted design also covers project-defined configuration and optional saves.
See [ADR 0044](adr/0044-game-configuration-and-saves.md).

**Exit**: one command produces runnable packages for target platforms.

## Phase 7. Stabilization / 0.1.0
Performance, diagnostics, docs, release automation, regression game.

- Public Rust API and persisted schema checks in CI under [ADR 0005](adr/0005-compatibility-policy.md). [#107](https://github.com/Manshooo/rgine/issues/107), [#127](https://github.com/Manshooo/rgine/issues/127)
- A local packaged platformer replay verifies movement, coin pickup, HUD, pause, resume and respawn. [#109](https://github.com/Manshooo/rgine/issues/109)
- The local suite checks all seven [iteration budgets](#iteration-budgets). CI checks the incremental rebuild and warm glTF import budgets and retains the timings. [#108](https://github.com/Manshooo/rgine/issues/108)

### Installed SDK for 0.1.0

The Windows x64 reference workflow starts with a versioned SDK ZIP.
The developer opens the launcher, creates a 3D Platformer project, presses
Play and can package the game from the tools. Cargo runs behind those
actions. The first native build requires the documented Rust and MSVC
toolchain. [ADR 0048](adr/0048-installed-sdk.md) defines the SDK contract.

1. Resolve installed SDKs and bind generated projects to their exact engine
   version. [#203](https://github.com/Manshooo/rgine/issues/203)
2. Use the selected SDK for editor Build, Play and Package.
   [#204](https://github.com/Manshooo/rgine/issues/204)
3. Retain the SDK and game packages from one candidate revision with their
   checksums. [#128](https://github.com/Manshooo/rgine/issues/128)

**Exit**: the installed Windows SDK opens a generated project and produces a
runnable package. CI verifies compatibility and the build and import budgets.
The local suite verifies the packaged platformer route and the desktop
iteration budgets.

## Engine development after 0.1

Phases 0–7, the render follow-ups and the first seven [post-MVP milestones](post-mvp-arcanists.md)
are complete. The [project status](../PROJECT_STATUS.md#post-mvp-7) records the
editor and Play checks. The game lives in [Arcanists](https://github.com/Manshooo/arcanists).
Engine fixtures exercise the public APIs with small reproducible scenarios.

### Scenes and presentation

| Milestone | Issues | Exit check |
| --- | --- | --- |
| [Post-MVP 5. Runtime transforms and presentation](https://github.com/Manshooo/rgine/milestone/14) | [#166](https://github.com/Manshooo/rgine/issues/166), [#186](https://github.com/Manshooo/rgine/issues/186), [#187](https://github.com/Manshooo/rgine/issues/187), [#169](https://github.com/Manshooo/rgine/issues/169) | Verified multi-part motion, camera follow and teleport at two display rates. [Measurements](adr/0037-runtime-transform-hierarchies.md#publication-cost) support full traversal. |
| [Post-MVP 6. Scene authoring and linked prefabs](https://github.com/Manshooo/rgine/milestone/15) | [#165](https://github.com/Manshooo/rgine/issues/165), [#167](https://github.com/Manshooo/rgine/issues/167), [#168](https://github.com/Manshooo/rgine/issues/168), [#223](https://github.com/Manshooo/rgine/issues/223) | Verified two linked placements, stable runtime state, source diagnostics, recovery and runtime-only primitive extraction. |
| [Post-MVP 7. Primitive colliders and editor creation](https://github.com/Manshooo/rgine/milestone/16) | [#188](https://github.com/Manshooo/rgine/issues/188), [#224](https://github.com/Manshooo/rgine/issues/224), [#225](https://github.com/Manshooo/rgine/issues/225), [#189](https://github.com/Manshooo/rgine/issues/189) | Verified all four shapes against mesh vertices, both creation modes, one-step undo and redo, preservation of existing nodes and legacy box snapshots in Play. |

[Hierarchy propagation](adr/0037-runtime-transform-hierarchies.md) (#166) supplies poses for interpolation (#186) and
[authored primitives](adr/0038-authored-primitive-nodes.md) (#167).
The collider helper (#188) builds on those primitives and feeds the editor preference (#189).
The source loader (#165) can proceed independently. Both the build and
[live prefab reload](adr/0039-linked-prefab-game-scene-reload.md) (#168) need its dependency list,
including missing paths and the GUID index after a failed lookup.

### Painted metal and portable material maps

The first playable Arcanists milestone runs from landing to a product in storage
after a save and restart. It can use temporary meshes and scalar materials.
Develop [painted metal support](https://github.com/Manshooo/rgine/milestone/23)
in parallel. Test the same surface with two wear settings on a rigid UV mesh.
The game consumes baked maps. Editing the graph, comparing reference images
and driving an external model belong to an independent authoring tool.

| Order | Engine deliverable | Verification |
| --- | --- | --- |
| [#215](https://github.com/Manshooo/rgine/issues/215) | Agree on image roles and a portable asset contract | Review color spaces, channels, mip levels, normal conventions and defaults with a synthetic fixture. |
| [#216](https://github.com/Manshooo/rgine/issues/216) | Load and validate external material maps | Track all inputs, report the failing map and keep existing scalar materials usable. |
| [#217](https://github.com/Manshooo/rgine/issues/217) | Sample metallic and roughness per pixel | Check known values and two instances with different maps under classic and supported bindless bindings. |
| [#218](https://github.com/Manshooo/rgine/issues/218) | Apply tangent-space normals | Compare a neutral map, a tilted normal and mirrored UVs under changing illumination. |
| [#219](https://github.com/Manshooo/rgine/issues/219) | Run a packaged scene with exported materials | Compare both wear settings from loose files and an archive, with the authoring tool absent. |

The current [glTF importer](../crates/asset/src/gltf_prop.rs) accepts opaque
materials with scalar factors. [MeshRegistry](../crates/render/src/scene.rs)
can attach a separate base color texture. Use that path for an early color
check. Full material acceptance requires the data maps and lighting checks above.

### Project settings and native backends

Start with a Windows x64 game that calls a small test DLL built from source.
The next milestone uses the same staging path with the byProd SDK.

| Milestone | Exit check |
| --- | --- |
| [Post-MVP 8. Project settings and plugins](https://github.com/Manshooo/rgine/milestone/17) | Migrate a fixture from `project.ron` to `project.settings.ron`. Edit plugins and subsystem choices in the editor. Verify the same configuration and DLL call in Play and a relocated package. Defer ECS selection until its shared semantics are defined. |
| [Post-MVP 8.1. byProd audio integration](https://github.com/Manshooo/rgine/milestone/24) | Switch one Windows x64 platformer executable between Kira and byProd. Verify one cue per pickup in Play and a relocated package, including a fresh session after Stop. Keep the default Kira build independent of the byProd SDK. |
| [Post-MVP 9. Native graphics backend](https://github.com/Manshooo/rgine/milestone/18) | Render a reference scene through native graphics APIs without wgpu. Compare output, frame times and resize recovery against the wgpu renderer. |
| [Post-MVP 10. Native physics backend](https://github.com/Manshooo/rgine/milestone/19) | Replay the same fixed-step route with rgine physics and Rapier. Compare movement, contacts and step costs with documented tolerances. |
| [Post-MVP 11. Native audio engine](https://github.com/Manshooo/rgine/milestone/20) | Mix overlapping cues through the audio API. Compare levels, pause, resume and shutdown with Kira in Play and a packaged game. |

#### Plugin verification

1. Agree on the [settings contract](https://github.com/Manshooo/rgine/issues/226)
   under [ADR 0045](adr/0045-engine-extension-points.md). For each build target,
   [stage native dependencies](https://github.com/Manshooo/rgine/issues/260)
   beside the game executable before launch and outside `game.pak`.
   [Compare Play and the package](https://github.com/Manshooo/rgine/issues/232)
   without any third-party audio SDK on the test machine.
2. Add the [byProd adapter](https://github.com/Manshooo/rgine/issues/262)
   alongside [Kira](adr/0046-kira-audio-backend.md). Configure the
   [coin event](https://github.com/Manshooo/rgine/issues/263) in Project Settings
   and [ship the runtime and banks](https://github.com/Manshooo/rgine/issues/264).
   [Check both providers](https://github.com/Manshooo/rgine/issues/265) with the
   real SDK locally. Keep ordinary headless tests independent of the SDK.

### Independent work

- [Reload related RON data](https://github.com/Manshooo/rgine/issues/266) when
  the [Arcanists production slice](post-mvp-arcanists.md#горячая-перезагрузка-данных)
  needs a recipe and building definition to change together. Measure latency
  and recovery from invalid edits separately from plugin startup.

- [Signal Run v2](https://github.com/Manshooo/rgine/milestone/21) tracks [#180](https://github.com/Manshooo/rgine/issues/180).
  Use the [Phase 4 evaluation plan](#signal-run-v2-after-phase-4) to compare the two versions on desktop and Android.
- [Platform input timestamps](https://github.com/Manshooo/rgine/milestone/22) tracks [#23](https://github.com/Manshooo/rgine/issues/23).
  Wait for [winit to expose event times](https://github.com/rust-windowing/winit/issues/1194).
  Preserve the timestamp source through recording and replay, with callback receipt time as the fallback.

## Scope note

Prioritize the work needed to ship a small game entirely on rgine.
The [Arcanists plan](post-mvp-arcanists.md) separates reusable engine features
from production rules, quests and other game decisions.

The remaining backlog includes broader animation and navigation support,
advanced audio, runtime material graphs, terrain, networking, iOS, consoles and a marketplace.
Script debugger integration depends on acceptance of ADR 0007.

Mod loading is a separate track. It needs asset mount priorities and conflict
resolution, a package format and manifest, and a versioned host API.
The mount layer also serves DLC, localization and patches. Games with a script
VM can reuse it. A Wasm backend depends on a need to isolate untrusted third-party code.
