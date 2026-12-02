# ADR 0039: Hot-reload linked prefabs in game-defined scenes

- Status: Accepted
- Date: 2026-12-02
- Issue: [#168](https://github.com/Manshooo/rgine/issues/168)

## Context

Signal Run resolves prefab placements at build time and embeds the compiled
level. The Phase 3 reload fixture resolves placements itself and writes a
flattened scene for the app to watch. A prefab edit alone therefore never
reaches that watcher. Reloading the entire compiled level would pick up the
edit but would replace entity handles held by gameplay systems.

## Decision

Under the opt-in `engine-app` feature `hot-reload`, let a game register a
live authored scene with its root path, type registry, GUID-to-source lookup,
deterministic lowering callback and component preparation callback. Use the
same registry instance throughout the session and the same lowering as the
game's build. Release builds continue to load `CompiledScene<T>` with
authoring disabled. [ADR 0019](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0019-compiled-scene-runtime.md)

Initial load and refresh both call the tracked source loader proposed in
[#165](https://github.com/Manshooo/rgine/issues/165). It reads the root scene
and referenced prefabs, then resolves inheritance and placement overrides.
Feed the resolved Truth to one persistent `SceneCompiler` bound to the
application's `World`. Poll for source changes at the existing refresh point
after simulation and before render extraction. Each refresh applies one
complete candidate, even when several files have changed.
[ADR 0023](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0023-development-asset-reload.md)

### Entity and component ownership

The compiler owns authored entity lifetimes, UUID mappings and parent edges.
It matches the placement root by placement UUID and each descendant by the
stable UUID derived from placement and source node. Surviving nodes retain
their handles across edits and moves. The compiler allocates inserted nodes,
reconciles hierarchy and references, and despawns removed nodes.
[ADR 0020](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0020-prefab-placements.md)

The game defines which component types the scene supplies. For every affected
node its preparation callback resolves references through `SceneEntities`
and queues the full authored update through `SceneEntityCommands`, including
removals when an optional component disappears or the node changes type.
Preparation must keep externally visible side effects out of validation.
Gameplay systems own all other components on surviving entities. For example,
a prefab edit can change an authored maximum health while the entity keeps
its runtime damage counter. [ADR 0022](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0022-incremental-scene-compilation.md)

### Failed attempts and recovery

Fingerprint the inputs actually read, including missing paths. A file-backed
GUID lookup must report its index as an input even when a GUID has no entry,
so adding the mapping alone triggers a fresh lookup. After failure, watch
both the active scene's dependencies and those discovered by the latest
attempt. Record the attempted fingerprints to avoid retrying identical bytes
every poll. After success, replace the watch set with the new dependencies.

A read, resolution, lowering or preparation error rejects the whole
candidate. Keep the last successful compiler snapshot and live scene active.
Report the failing path and cause. For lookup errors include the GUID and
placement when known. For game payload errors map the resolved UUID back to
its source node and placement, identifying the containing scene for a local
override. Correcting a watched input runs the same pipeline on the next
poll. An initial load error is returned to the caller before simulation.

## Verification

- Start the development fixture with two placements of one linked prefab.
  Give both distinct local overrides and a game-defined component. Edit an
  inherited field in the prefab file alone. In the same running process,
  observe the new value on both instances and both original overrides.
- Attach a runtime counter, record entity handles, then insert, reparent
  and delete prefab children. Check edges and UUID mappings in both
  placements, stable handles and counters on survivors, and removal of
  authored components that the new payload no longer supplies.
- Exercise an unmapped GUID, a missing file, malformed prefab contents and
  a game payload rejected during preparation. For each failure check the
  diagnostic and the last valid hierarchy and values. Repair only the
  relevant index or source file and observe recovery in the running game.
