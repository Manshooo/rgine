# Project status
**Date**: 2026-12-13
**Milestone**: Post-MVP 7 - Primitive colliders and editor creation
**Version**: 0.1.11-dev

## Phase 0 exit
Both criteria hold:

- an empty window runs - `cargo run -p engine-app --example empty_window` opens a window and closing it returns from `run`;
- `cargo check --workspace --locked` and `cargo test --workspace --locked` pass, on top of fmt, clippy, the MSRV toolchain, `cargo deny check all` and `cargo xtask check-deps`, all required by the branch ruleset.

The Phase 7 suite measures the cross-cutting iteration budgets.

## Done
- [x] Cargo workspace skeleton
- [x] Domain/app crate boundaries
- [x] Rust toolchain policy and a CI job for the minimum supported Rust version
- [x] Dual MIT OR Apache-2.0 licensing
- [x] Repository name and canonical URL: `rgine`, https://github.com/Manshooo/rgine
- [x] ADR structure
- [x] CI for desktop, the Android target, MSRV, dependency policy and boundaries
- [x] Minimal core time/logging
- [x] Minimal winit bootstrap
- [x] CLI bootstrap
- [x] ADR 0003 type registry and reflection
- [x] ADR 0004 authoring data model
- [x] ADR 0005 compatibility and versioning policy
- [x] ADR 0006 no code hot reloading in 0.1
- [x] ADR 0007 gameplay scripting layer (Proposed - deferred, no scripting in 0.1)
- [x] ADR 0009 platform is a replaceable backend; `app` no longer depends on `winit`
- [x] `cargo xtask check-deps`: editor/devtools unreachable from runtime crates, backend crates named only by the crate that owns them (ADR 0009)
- [x] `cargo deny` with a permissive-only licence allow-list, fatal advisories and crates.io as the only source
- [x] Iteration budgets defined in ROADMAP
- [x] An empty window that opens and closes cleanly

## Phase 1 exit

- The fixed-update benchmark measures 1,000 and 100,000 entities in CI. On the local Windows run, the median at 1,000 entities was 1.81 µs per update.
- The deterministic replay test records and serializes input, then verifies that replay produces the same world state. The `engine-app` and `engine-ecs` test suites passed locally.
- The type registry and reflection derive, archetype and sparse storage, filtered queries, change detection, deferred commands, relationships, required components and hooks are in `master`. The app runs the deterministic ECS schedule with fixed steps, plugins and input recording.
- [Issue #23](https://github.com/Manshooo/rgine/issues/23) tracks native OS timestamps as follow-up work. The current input adapter supplies monotonic receipt timestamps with explicit provenance.

## Phase 2 exit

Phase 2 uses wgpu 30.0.2 with minimum Rust 1.87. The [surface spike](https://github.com/Manshooo/rgine/issues/37) exercises the platform contract in [ADR 0014](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0014-render-backend-and-surface-lifetime.md). The app presents a clear color through the regular window loop ([#38](https://github.com/Manshooo/rgine/issues/38)), and the clear pass now executes through the compiled render graph ([#39](https://github.com/Manshooo/rgine/issues/39), [ADR 0015](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0015-render-graph.md)). The [quick start](README.md#первый-запуск) shows how to run the example and the input replay test.

The graph culls unused passes and reuses transient allocations ([#40](https://github.com/Manshooo/rgine/issues/40), [#41](https://github.com/Manshooo/rgine/issues/41), [ADR 0016](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0016-transient-render-graph-allocations.md)). The resource table supports vertex, index and uniform buffers, sampled textures and samplers, and adapter-selected classic or draw-uniform bindless bindings ([#42](https://github.com/Manshooo/rgine/issues/42), [#55](https://github.com/Manshooo/rgine/issues/55), [#44](https://github.com/Manshooo/rgine/issues/44), [ADR 0017](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0017-render-resource-table.md)).

The procedural ECS scene renders opaque metallic-roughness materials, directional shadows and a skybox ([#43](https://github.com/Manshooo/rgine/issues/43), [#46](https://github.com/Manshooo/rgine/issues/46), [#47](https://github.com/Manshooo/rgine/issues/47), [#48](https://github.com/Manshooo/rgine/issues/48)). The build caps shader variants, CI validates the pipeline catalogue, and the renderer prepares the applicable pipelines before first use ([#45](https://github.com/Manshooo/rgine/issues/45), [#49](https://github.com/Manshooo/rgine/issues/49)).

The [exit run](https://github.com/Manshooo/rgine/issues/51) passed on the approved Windows machine with a Core i7-9850H and Intel UHD Graphics 630. With DX12, classic bindings and a 1280 × 720 SDR drawable in Immediate mode, the 20-second orbit delivered 13,260 frames at 662.84 presents/s, with p99 at 3.05 ms and a maximum interval of 19.47 ms. Three graphics pipelines were prepared before the 120-frame warmup. The warmup and orbit each created zero pipelines. The [measurement protocol](docs/render-v1-measurement.md) defines the workload and thresholds and records the originally specified RTX 3060 configuration.

The Linux CI host job enforces the 10-second incremental gameplay build budget using the procedural scene example. Deferred rendering work is tracked in [Render follow-ups](https://github.com/Manshooo/rgine/milestone/9).

## Phase 3 exit

The [acceptance report](docs/phase-3-exit.md) records the save and load round-trip, three-way RON merge and hot reload in the running scene. The measured import, asset reload, shader reload and incremental build stayed within their budgets. The scripting review kept gameplay in Rust for 0.1, with tuning and transitions exposed as data.

## Phase 4 exit

The [platformer verification](docs/phase-4-exit.md) records the desktop and Android runs, including coin collection, checkpoints, pause, and live tuning and HUD reload.

## Phase 5 editor

The [editor verification](docs/phase-5-exit.md) covers authoring, saving and reopening scenes. Undo and redo replay the Truth journal, and asset references use stable GUIDs. [Issue #193](https://github.com/Manshooo/rgine/issues/193) tracks opening game projects and running them in a general-purpose editor.

## Phase 6

The launcher and CLI share the Empty Project and 3D Platformer templates.
The launcher remembers the installed editor selected for each project.
The platformer uses Kira for its coin pickup cue and resolves the cue by
GUID. New platformer projects configure the editor's Play button to run
the game's development executable.

`engine-cli package` supports Windows x64, Linux x64, Intel and Apple Silicon
macOS, and Android arm64 and x64. The desktop package contains the executable
and its runtime payloads. The Android package includes the same payload layout
under `assets/` and uses a project-local debug signature. See the
[platformer packaging commands](templates/platformer-3d/README.md#android).

The relocated Windows x64 and Linux x64 packages opened the level and
produced the coin cue. Both signed Android APKs opened the level, accepted
touch input and produced the cue on an Android 35 AVD. The arm64 APK ran
with Android's ABI translation. The relocated macOS arm64 and Intel packages
both rendered their first frame on Metal on GitHub's hosted VMs.
[Package verification](docs/phase-6-package-verification.md)

The package launch matrix has evidence for all six targets on `phase-6`.
[Phase 6 milestone](https://github.com/Manshooo/rgine/milestone/7)
[Package launch matrix](https://github.com/Manshooo/rgine/issues/106)

## Phase 7

The launcher and CLI discover a relocatable SDK beside the installed tools.
New SDK projects record the exact engine version, and the platformer copies
the shipped lockfile. The launcher resolves installations through its
per-user registry. Build and package use the resolved SDK's bundled sources.
The editor runs a configured build before Play and exposes the native
package command under Development tools.
[Installed SDK workflow](apps/launcher/README.md#use-an-installed-sdk)

The local Windows x64 SDK fixture opened Empty Project without Rust on PATH.
The platformer rebuilt on Play after a Rust source edit. The editor packaged
the game, and the project owner confirmed it rendered after relocation.
The build and package preserved the generated lockfile.

The [Windows candidate workflow](docs/phase-7-windows-candidate.md) builds a
versioned SDK and platformer from one commit and records SHA-256 checksums.
The local archive smoke test verified launcher startup, Empty Project, editor
frame presentation and the relocated game with Rust removed from `PATH`.
The workstation quickstart reached the first platformer frame in 82.9 s
with Rust, MSVC and the Cargo registry cache already available. The test
used a new project and build directory, and ran the configured Play
commands directly.

The [stabilization checks](docs/phase-7-stabilization.md) cover the Rust API,
persisted schemas and migrations in CI. The packaged platformer replay and
all seven iteration budgets run locally. CI also measures the incremental
build and warm import budgets.
[Phase 7 milestone](https://github.com/Manshooo/rgine/milestone/8)

## Post-MVP 1

The [two-body fixture](docs/adr/0042-moving-reference-frames.md#measurements)
passes the 6.283 mm position budget, including 128 return trips between
moving frames. The [runtime tests](crates/app/tests/runtime_views.rs)
rebuild a colony view at the same game tick as a headless run.
The [game clock](docs/adr/0050-runtime-identities-and-game-time.md)
keeps advancing on desktop focus loss and freezes on explicit pause.
[Post-MVP 1 milestone](https://github.com/Manshooo/rgine/milestone/10)

## Post-MVP 2

The [region tests](crates/app/tests/regions.rs) compare detailed and interval
updates, switch active regions and restore paused or in-flight checkpoints.
They verify event order after a restart and preserve the live state on failure.
See [ADR 0051](docs/adr/0051-region-simulation-and-checkpoints.md)
and [Post-MVP 2](https://github.com/Manshooo/rgine/milestone/11).

## Post-MVP 3

The [surface tests](crates/app/tests/surface.rs) walk 1,000 equatorial edges
across ten seams on a 400,002-cell planet, check reciprocal adjacency and
reroute an agent around a three-cell obstruction. They also check picking
on moving bodies and rejection of stale or occupied landing previews.
Arcanists maintains its gameplay, windowed replay and save scenarios separately.
See [ADR 0052](docs/adr/0052-planet-surfaces.md) for replay commands and
geometry counts for [Post-MVP 3](https://github.com/Manshooo/rgine/milestone/12).

## Post-MVP 4

The [orbital fixture](apps/orbital-fixture) plays assembly, launch and arrival
on a moving target, then picks a landing site and resumes after a checkpoint.
The Windows package verified one distant delivery, construction and a single
reward. [ADR 0053](docs/adr/0053-orbital-transitions.md) records repeatable
commands, focus and pause checks, and timings for 100 buildings and 250 agents
per developed planet.

## Post-MVP 5

A compiled hierarchy now drives meshes and cameras from local poses. The
headless fixtures verify arc interpolation, reparenting a camera subtree
between catch-up steps, refresh, teleport and damped tracking at two display
rates. [ADR 0037](docs/adr/0037-runtime-transform-hierarchies.md)
records the contract and release timings for the chain, forest and colony.

## Post-MVP 6

The platformer build and live game scenes share a tracked prefab loader.
Headless tests edit two placements, trace invalid fields to the source or
override, and preserve entity handles and runtime damage through hierarchy
changes. A separate runtime-only build extracts two tinted primitives and
their game markers from the same cooked fixture. See the [scene workflow](docs/adr/0039-linked-prefab-game-scene-reload.md)
and [primitive contract](docs/adr/0038-authored-primitive-nodes.md).

## Post-MVP 7

[Primitive creation](apps/editor/README.md#create-a-primitive) supports all
four shapes with an optional collider. Tests compare actual mesh vertices
with [collision dimensions](docs/adr/0038-authored-primitive-nodes.md#optional-collision-geometry),
round-trip the old box payload and exercise both editor settings under a
transformed parent. Rejected shapes preserve Redo. A Windows racer run
opened a saved scene containing eight primitives, reported physics contact,
reloaded its UI and captured 120 frames.
