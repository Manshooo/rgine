# Changelog

All notable changes to rgine are recorded here, in [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) format.

Entries are written in the pull request that makes the change, under `Unreleased`, and moved into a dated section at release time. Versioning follows [ADR 0005](docs/adr/0005-compatibility-policy.md); the pre-1.0 mapping onto version positions is in [CONTRIBUTING](docs/CONTRIBUTING.md#versioning-and-releases).

## [Unreleased]

### Added
- Editor users can enable automatic colliders for new primitives. The preference starts off and never changes existing nodes. Undo and redo include the collider (#189).
- Create cubes, planes, cylinders and spheres under a selected parent from the editor. Preview and Play use the authored local pose and tint without importing a mesh (#224).
- Project Play accepts resolved primitive geometry and sensor state. Existing box snapshots retain their original dimensions and body offsets (#225).
- Games and tools can derive validated box, sphere and Y-cylinder colliders from authored primitive world matrices. Visual installation remains independent of physics (#188).
- Systems can queue a spatial handoff with `Commands::edit` and `scene::reparent`. `KeepWorld` preserves the mesh transform and camera orientation using earlier queued edits, and rejects a collapsed ancestor of the new parent (#222).
- Linked game scenes share a tracked source loader across builds and hot reload. Rejected edits identify the source node and placement. Cooked scenes can mix game data with four built-in primitive shapes (#165, #167, #168, #223).
- [Runtime hierarchies](docs/adr/0037-runtime-transform-hierarchies.md) publish world poses from parent-relative transforms. Meshes and cameras interpolate between fixed updates, and an optional damped camera follows a target at display cadence (#166, #186, #187, #169).
- Rigid glTF instances can play independent transform clips and camera shots on game time, handing control to a moving destination once. The [Windows orbital fixture](docs/adr/0053-orbital-transitions.md) checks two-region saves and measures frame, update and switch costs (#146–149).
- Games can generate closed planetary grids, pick cells on moving bodies, reserve footprints and route agents around changing obstacles (#141–145).
- Games can switch regions between detailed and interval updates, process ordered completions and restore a running world from a versioned checkpoint (#138–140).
- Games can convert double-precision poses between moving frames and extract camera-relative scene transforms. The two-body precision fixture measures every conversion leg (#134, #135).
- Generated and compiled objects can keep stable runtime IDs across view changes (#136). Fixed-step games can pause gameplay and physics while continuing to process menu input. The platformer uses the shared game clock (#137).
- PBR scenes can use prefiltered HDR cubemaps for specular reflections. Try `procedural_scene --reflections` to compare smooth and rough metal (#70).
- Compute passes can fill four storage buffers or four storage textures in one dispatch on supported adapters (#58).
- Compatible window replacements now retain the graphics device, resource handles and pipelines across suspend and resume. A lost device rebuilds scene resources from CPU data (#57).
- On GPUs with non-uniform texture and sampler indexing, the opaque pass draws up to 32 consecutive instances of identical geometry together, even when their materials differ (#56).
- New 3D Platformer projects can run their development build using the editor's Play and Stop controls (ADR 0047).
- The project editor can place linked prefabs, edit rendering, physics, UI, input and audio settings, and run build and profiling tools. Its console shows Play diagnostics and tool results.
- The editor assigns glTF meshes by GUID and reports broken references in its console. Viewport gizmos, Inspector edits and hierarchy changes share the Truth undo history.
- The desktop editor creates and opens RON levels, edits the hierarchy through Truth and saves stable object IDs.
- The desktop `platformer-3d` template runs a four-coin level with a checkpoint, live HUD, pause and restart. Fixed sensors report overlaps with kinematic characters.
- Authored UI can display game-published text and dispatch typed button actions through pointer, touch and keyboard focus (ADR 0035).
- Authored game UI draws text, images and panel backgrounds over a 3D scene. Development builds can reload XML layouts and CSS styles without discarding the current overlay on syntax errors (ADR 0034).
- Game UI renders shaped text through a bounded glyph atlas with incremental texture uploads and Canvas clipping (ADR 0033).
- Styled game UI resolves to logical widget and content rectangles with reusable shaped label and button text (ADR 0032).
- Game UI can load project font faces and prepare measured glyph runs with kerning, fallback and wrapping in logical pixels (ADR 0031).
- Games and UI can batch ordered screen-space quads and lines with textures, affine transforms, nested clipping and alpha blending over the 3D scene (ADR 0030).
- Development builds can reload validated RON gameplay settings. Deflection Arena exposes movement speed, a strike speed curve and strike transitions.
- Scene rendering interpolates opted-in physics bodies between fixed steps and snaps to the new pose on respawn.
- Game UI widgets resolve CSS layout and typography, including inherited text styles and interaction states (ADR 0029).
- Games can load XML widget trees with reusable panels, labels, images and buttons in `engine-ui` (ADR 0028).
- Kinematic bodies can follow prescribed movement and deflect dynamic bodies. Deflection Arena exercises this with cylinder colliders, bouncing projectiles and a modal Input Actions context.
- Games can request collision-aware kinematic movement and read the grounded result (ADR 0027).
- Apps can opt into fixed-step 3D physics with ECS bodies, box and sphere colliders, simulated poses, and contact and sensor events (ADR 0026).
- Fixed-step systems can read game-defined input actions resolved through prioritized and modal contexts. UI can consume physical events before gameplay resolves them, and recorded input replays through the same routing (ADR 0025).
- Development builds can reload scene WGSL in a running game. A shader error reports the affected source and keeps the last working pipelines.
- Development builds can hot reload a static glTF prop, its external buffers, its optional KTX2 base color and its authored scene while the game is running.
- Development scenes reconcile Truth snapshots incrementally, preserving live entities and rebuilding affected authored components and hierarchy edges.
- `engine-cli migrate` validates authored project scenes and prefabs and writes a migrated project copy. Authored RON schema v2 groups each object's reflected type name and version.
- The Git merge driver combines independent RON scene and prefab edits by object UUID and field, and reports conflicts with the affected object and field.
- Truth scenes can link prefab assets, persist per-node property overrides, and resolve inherited hierarchy and references before compilation.
- `engine-scene` compiles Truth into deterministic runtime scenes with hierarchy and references. Shipped games can load compiled scenes with the `authoring` feature disabled.
- `engine-scene` saves and opens versioned RON scenes with stable node IDs, hierarchies and authored references.
- `engine-scene` stores reflected authoring objects and stable references in Truth. Its journal can rewind object creation, reparenting, property edits and subtree deletion (ADR 0004).
- Static glTF props accept uncompressed RGBA8 KTX2 base color maps with authored mip levels and linear or sRGB sampling.
- Static glTF props can be imported with cached geometry, node transforms and opaque PBR factors. The `gltf_prop` example displays a level marker with an external mesh buffer.
- Pure asset imports can reuse a disk artifact keyed by source bytes, normalized settings and a versioned importer name.
- Source assets keep their GUID and importer settings in a versioned RON sidecar. Scanning detects duplicate GUIDs and reports both source paths.
- The procedural scene example can run the Render v1 camera benchmark and write pipeline preparation timings and raw frame intervals to JSON.
- The renderer prepares the scene pipelines before drawing and reports pipeline creations during frame delivery. CI validates the full scene catalogue in both resource binding modes.
- The procedural scene uses diffuse hemisphere lighting to show a colored floor reflection on shaded dielectric surfaces.
- The procedural scene renders directional cast shadows on metallic-roughness surfaces in both resource binding modes.
- The procedural scene draws a generated skybox that follows camera rotation and stays behind opaque geometry.
- Procedural meshes support metallic-roughness surfaces lit by a configurable directional light. The scene example compares smooth and rough dielectric and metal spheres using both resource binding modes.
- The renderer selects classic or draw-uniform bindless sampled bindings at device startup. The procedural scene renders a checkerboard through both layouts, with a classic override for comparisons (ADR 0017).
- Render resource tables own sampled texture views and samplers. Classic bind groups keep their handles across compatible replacements and remain valid during texture uploads (ADR 0017).
- The procedural scene example renders ECS cameras and meshes with a depth buffer. Scene extraction follows the fixed schedule, and native surface reattachment rebuilds GPU resources from stable mesh keys.
- Each drawable owns a resource table for vertex, index and uniform buffers with device-scoped handles and classic uniform bind groups (ADR 0017).
- The compiled render graph plans physical storage after pass culling. Described transients with equal descriptors reuse one backend allocation when their lifetimes do not overlap (ADR 0016).
- A compiled render graph validates resource dependencies and runs passes in deterministic order. The clear-window example presents the graph's exported backbuffer (ADR 0015).
- The windowed App loop can present GPU frames on redraw and release its drawable on suspension. Run `cargo run --locked -p engine-app --example clear_window` for the clear-color example (ADR 0014).
- A wgpu 30.0.2 surface example exercises clear-color presentation, resize and recreation through the platform's native drawable lifecycle (ADR 0014).
- Fixed-step input recording and headless replay with a versioned format. CI compares replayed world state and measures ECS updates at 1,000 and 100,000 entities (ADR 0013).
- Serializable physical keyboard, mouse, and touch input in platform event batches. The winit backend stamps inputs when its callback receives them.
- App plugins register components, resources, and systems. The same fixed-step simulation runs in the windowed app and headlessly, with a configurable catch-up limit.
- A single-threaded ECS schedule runs systems in registration order and applies commands at explicit stage boundaries (ADR 0012).
- Typed ECS relationships with a reverse index and cycle rejection. `ChildOf` uses the same storage and limits each child to one parent (ADR 0010).
- ECS components can declare required defaults and add/remove hooks on their shared type registration. Hooks observe the completed structural change and can queue follow-up commands (ADR 0010).
- ECS `Commands` defer entity spawns, despawns, and component edits until the stage boundary. Commands apply in recording order and skip stale entity handles (ADR 0010).
- Tick-based ECS change detection. `Added` and `Changed` queries match the current tick or a window since a system's previous run, including across tick wraparound.
- `engine-ecs` queries borrow whole component types and visit archetypes in creation order. Queries support shared and mutable component references, `With` and `Without` filters, and disjoint mutable access by entity.
- `engine-core` type registry and `Reflect` derive for struct fields, enum variants and schema versions (ADR 0003). Editor labels, tooltips and field ranges are available with the `editor-metadata` feature.
- `cargo xtask check-deps` checks ownership of `engine-core-macros` and `engine-ecs-macros` (ADR 0011).
- `engine-ecs` component registration and `Component` derive. Component storage kind is tracked in the shared type registry, and `World` stores components in dense archetype columns or sparse sets (ADR 0010).
- ADR 0003: type registry and reflection.
- ADR 0004: authoring data model, splitting `Truth` from the runtime ECS `World`.
- ADR 0005: compatibility and versioning policy.
- ADR 0006: no code hot reloading in 0.1.
- ADR 0007: gameplay scripting layer, proposed and deferred.
- ADR 0008: development workflow.
- ADR 0009, recording that `platform` is a replaceable backend and is bound by the backend API rules.
- ADR 0010: the phase 1 ECS data model - entity identity, storage kind per component type, archetypes, deferred structural change, tick-based change detection, hooks and required components, and relationships with the hierarchy built on them.
- ADR 0011: derive macros live in a proc-macro crate owned by the crate whose trait they implement, re-exported under the name of the owner, emitting paths through the owner only, and named by nobody else - enforced the way backend ownership already is.
- `engine-ecs` public API: `Entity` and `World`, the first two items of the phase 1 surface named by ADR 0010. An entity is an eight-byte handle of index and non-zero generation - so `Option<Entity>` is eight bytes too - handed out by an allocator whose free list is threaded through the entity slots themselves and reused last-in-first-out. Despawn raises the generation, which is what makes a stale handle detectable; a slot whose generation cannot be raised again is retired rather than reused. `World` currently offers `spawn_empty`, `despawn`, `contains` and `entity_count`.
- `engine-platform` public API: `PlatformApp`, `run`, `Commands`, `Command`, `Event`, `WindowEvent`, `WindowId`, `WindowDesc` and `PlatformError`, all owned by the crate and free of backend types (ADR 0009).
- `App::with_window`, so the opened window is described by the caller.
- Unit tests for command recording and for the application's loop policy; both run without an event loop.
- `xtask` crate and `cargo xtask check-deps`, asserting the boundaries in ARCHITECTURE.md over the `cargo metadata` graph: editor-side crates unreachable from runtime crates, domain crates not naming apps, and backend crates named only by the crate that owns them (ADR 0009). Wired into CI as the `boundaries` job.
- `LICENSE-MIT` alongside `LICENSE-APACHE`: the workspace is dual-licensed `MIT OR Apache-2.0`, the licensing every Rust dependency of ours already assumes.
- `deny.toml` and the `deny` CI job, running `cargo deny check all`: a permissive-only licence allow-list, fatal advisories, crates.io as the only source, and duplicate versions reported rather than fatal.
- `msrv` CI job, checking the workspace on 1.85 - the MSRV recorded in `[workspace.package]` and, until now, never tested.
- Dependency and toolchain policy in `CONTRIBUTING`, covering what raising the MSRV requires and what adding a dependency requires.
- `empty_window`, an example on `engine-app`, so the phase 0 exit criterion - an empty window opens and closes cleanly - can be run rather than asserted: `cargo run -p engine-app --example empty_window`.
- `.gitattributes` pinning line endings and binary asset handling.
- `CHANGELOG.md`.
- Pull request and issue templates.
- `.github/setup-repo.sh`, an idempotent bootstrap for the label taxonomy and the roadmap-phase milestones.
- Iteration budgets in `ROADMAP.md`, to be enforced in CI.
- `.github/rulesets/master-protect.json`, the branch ruleset as version-controlled data.

### Changed
- The workspace requires Rust 1.89 for the Rapier dependency graph (ADR 0026).
- The render graph executes only passes that contribute to exported outputs or are declared with side effects, along with their dependencies. Register externally observable work with `add_side_effect_pass` (ADR 0015).
- The workspace minimum Rust version is 1.87 to support wgpu 30.0.2 (ADR 0014).
- `World::get` returns a `ComponentRef` guard so the shared borrow stays active while the reference is in use. Dereference the guard or use `Option::as_deref()` at call sites that need `Option<&T>`.
- ADR 0010 is `Accepted`. It was recorded as `Proposed` when the model was written; phase 1 now implements it, and an issue carrying `needs-adr` does not start against a proposal.
- `engine-app` drives the event loop through `engine-platform` instead of `winit`. `App::run` now returns `Result<(), PlatformError>`; it previously returned `Result<(), winit::error::EventLoopError>`.
- `engine-platform` selects `winit`'s `android-native-activity` feature when targeting Android. The Android CI job could not build `android-activity` without it.
- `ARCHITECTURE.md`: where derive macros live and the boundary that keeps them there (ADR 0011).
- `ARCHITECTURE.md`: two data levels, backend API rules extended to `platform`, boundaries enforced by `xtask` rather than convention including backend containment, and the API/schema snapshot boundary marked as not yet implemented.
- `ROADMAP.md`: per-phase additions and a mod-loading track separated from scripting.
- `CONTRIBUTING.md`: full development pipeline.
- CI now triggers on `master` rather than `main`, which is where the default branch actually is - no push to it had ever run CI. Runs superseded by a new push are cancelled, the cargo registry is cached, builds use `--locked`, and the Android job skips `xtask`, which is host-only tooling.
- `Cargo.lock` is committed instead of ignored, since the workspace produces binaries.
- `license` in `[workspace.package]` is `MIT OR Apache-2.0` rather than `Apache-2.0`.
- Engine crates depend on each other through `[workspace.dependencies]` entries carrying both a path and a version, instead of bare paths. A path dependency with no version requirement is a wildcard, which `cargo deny` rejects for a publishable crate; the version now lives in one place and a release bumps it once.
- `master-protect` requires the `boundaries`, `msrv` and `deny` checks. `cargo xtask check-deps` ran on every pull request but could not block one, so the boundaries it exists to enforce were advisory; the same would have been true of the two new checks.

### Removed
- The `two_colonies` and `planet_surface` example targets moved to the separate Arcanists project. Run `cargo test --locked -p engine-app --test regions --test surface` for the engine checks.
- `engine_ecs::VERSION`. It was the placeholder a bootstrap crate carries to have a public item at all; ADR 0010 enumerates the phase 1 surface of this crate and it is not on the list.
- `winit` from `crates/app/Cargo.toml`. The workspace now names the windowing backend in `crates/platform` only.
- `engine_platform::window::run_empty_window`. Opening a window is loop policy and belongs to `app`.

### Fixed
- Graphics startup tries one native API at a time, preferring DX12 on Windows. The WGPU_BACKEND environment variable can restrict the available APIs.
- `cargo check` for `aarch64-linux-android` failed because `android-activity` refuses to compile without a backend feature. `engine-platform` now selects `android-native-activity` for Android targets.
- A closed window left the process running. The winit backend kept the default `Wait` control flow, so the loop slept instead of iterating: the application was updated only when the OS delivered an event, and the `Exit` command recorded from that update was applied on whatever unrelated message happened to arrive next. The backend now polls, which is also what the documented "once per loop iteration" contract and a fixed timestep require.
- `actions/checkout` bumped to v5; v4 targets the deprecated Node.js 20 runtime.
