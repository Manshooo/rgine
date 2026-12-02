# ADR 0037: Runtime transform hierarchies

- Status: Accepted
- Date: 2026-12-02
- Issue: [#166](https://github.com/Manshooo/rgine/issues/166)

## Context

Signal Run moves a robot by recomputing the world pose of each mesh part.
The prefab already describes those parts relative to their parents.
The [scene loader](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0019-compiled-scene-runtime.md) installs the corresponding
`ChildOf` edges, but scene extraction currently reads a world-space
`Transform` on each camera or renderable. Giving every existing edge spatial
meaning would move objects in scenes that already bake their world poses.

## Decision

In `engine-app`, a game opts an entity in by supplying a `LocalTransform`
with translation, unit quaternion rotation and scale. Game code or the scene
lowering callback owns this input. The app publishes a derived
`WorldTransform` on each participating entity for runtime systems to read.
Derived data is rebuilt from the local poses and ECS edges on load.
The compiled scene format and the ECS relationship API need no changes.

A local pose inherits from its immediate `ChildOf` target if that target also
has a local pose. Otherwise the entity is a spatial root. A grouping node that
should pass a pose to its children supplies an identity local pose. A legacy
`Transform` supplies an independent world pose, even when its entity has a
parent. If both inputs exist, scene extraction uses the local hierarchy.
Removing the local input removes its derived output at the next propagation
and restores the legacy extraction path if a `Transform` is present.

For column vectors, the local matrix is `T * R * S`. A root publishes this
matrix. Each child publishes `parent_world * local_matrix`. Store the full
affine result because rotating a child below a non-uniformly scaled parent
can produce shear. Also accumulate a unit world orientation in the same
traversal as `parent_orientation * local_rotation`, starting at identity.
This gives cameras a rigid orientation even under mirrored or zero scale.

An explicit spatial reparent operation lets the caller choose KeepLocal or
KeepWorld. KeepLocal changes the edge while retaining the local pose. KeepWorld
computes the child's new local matrix as inverse(new parent world) * old child
world, using identity for a spatial root. Evaluate both poses from the current
local inputs and edges at the time the operation is applied. Choose the local
rotation that preserves the published world orientation and verify that TRS
recomposition reproduces the required matrix within numerical tolerance.
If the parent is singular or no such local TRS exists (for example due to
shear), return an error before changing the edge or local pose. Commit both
changes together. Direct edits to ChildOf keep their existing KeepLocal semantics.
Removing the edge or
despawning the parent makes its surviving local children spatial roots.
Removing only the parent's local pose has the same spatial effect and leaves
the edges intact. Descendants compose from the new root in each case.
The existing single-parent and cycle checks on `ChildOf` govern all edits.

## When world poses become current

The app propagates parent before child after setup, before the first system
or scene snapshot can read the world. It repeats the pass at the end of
**each** fixed step, after the schedule has applied deferred commands and
completed physics writeback. Systems within a step read the last published
poses. Edits made during that step become visible together at its end,
including between two catch-up steps in the same frame.

Use the same propagation operation after a successful scene refresh, before
the next system read or extraction, even on a frame with zero fixed steps.
The [incremental compiler](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0022-incremental-scene-compilation.md) retains
ownership of authored edges. A rejected scene update retains the published
poses. Expose the operation to callers that edit a bare world or use
`Simulation::world_mut` between advances so they can publish a completed
batch before reading it. Extraction itself only reads the published world.

Start with a full traversal at each publication boundary. This trades work
proportional to the participating forest for a single rule covering component
edits, relation changes and despawns. Dirty-subtree tracking can later
preserve the same observable boundaries. Measurement and optimization are
tracked in [#187](https://github.com/Manshooo/rgine/issues/187).

## Scene extraction

Emit each opted-in renderable once using its published matrix followed by its
optional `NodeMatrix`. A refreshed prop instance likewise postmultiplies its
instance offset onto the entity matrix. For an opted-in camera, transform the
local origin by the published matrix for its eye position and invert the rigid
pose formed by that position and the accumulated orientation for its view.
Use the existing first-camera-in-query-order rule across both pose sources.

Legacy cameras and renderables retain their world-space and physics
interpolation behavior. Local hierarchies use the published fixed-step pose at
every render alpha. Render interpolation is tracked in
[#186](https://github.com/Manshooo/rgine/issues/186). Physics continues to write world-space `Transform`.
Driving a local hierarchy from a physics body requires game code to update
its local root before publication. Moving reference frames belong to
[#135](https://github.com/Manshooo/rgine/issues/135).

## Verification

- Reparent and detach with both policies. Compare local values for KeepLocal
  and the world matrix and orientation for KeepWorld. Verify that singular
  parents, unrepresentable shear and cycles leave both edge and pose intact.

- Instantiate a root, a rotated child and a mesh grandchild through the scene
  loader. Translate, rotate and non-uniformly scale the root. Compare each
  published matrix with an independently composed product, including a
  sheared case, and check the extracted mesh matrix including its node offset.
- Edit a local pose, queue a reparent, detach the child and despawn its parent
  after reattachment. Check the child's local values and the grandchild's
  world pose on both sides of publication. Repeat with the parent's local
  component removed and with a rejected cycle.
- Read the fixture after setup, between catch-up steps and after a scene
  refresh with zero steps. A failed refresh must preserve the previous result.
- Exercise a hierarchy camera under scaled ancestors, a legacy camera and a
  legacy mesh with a `ChildOf` edge. Check camera selection, the expected
  view and model matrices, and legacy interpolation in the CPU scene snapshot.
  All checks run headlessly.
