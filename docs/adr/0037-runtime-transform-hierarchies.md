# ADR 0037: Runtime transform hierarchies

- Status: Accepted
- Date: 2026-12-02
- Milestone: [Post-MVP 5](https://github.com/Manshooo/rgine/milestone/14), #166, #186, #187, #169, #222
- Updated: 2026-12-13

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

Use `scene::reparent(world, child, parent, policy)` with `Some(parent)` to
attach or change parents and `None` to detach. `ReparentPolicy::KeepLocal`
changes the edge while retaining the local pose. `ReparentPolicy::KeepWorld`
computes the child's new local matrix as inverse(new parent world) * old child
world, using identity for a spatial root. Evaluate both poses from the current
local inputs and edges at the time the operation is applied. Choose the local
rotation that preserves the published world orientation and verify that TRS
recomposition reproduces the required matrix within
`1e-5 * max(1, abs(expected))` per element in local and world space.
If the parent is singular or no such local TRS exists (for example due to
shear), return an error before changing the edge or local pose. Commit both
changes together. Direct edits to `ChildOf` keep their existing KeepLocal semantics.
Removing the edge directly or despawning the parent makes its surviving
local children spatial roots.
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

For a handoff in a system, queue the whole operation after the pose edits
that should contribute to it. For example, if the robot moves before it
hands an object to a building, use the robot's updated local pose.

```rust
commands.insert(robot, next_robot_pose);
commands.edit(cargo, move |world, child| {
    if let Err(error) = scene::reparent(world, child, Some(building), scene::ReparentPolicy::KeepWorld) {
        eprintln!("Handoff failed, keeping the previous parent. {error}");
    }
});
```

At the stage boundary the callback sees earlier queued changes. It is
skipped if the cargo has already despawned. A successful call updates the
edge and local pose together, so later commands can use them immediately.
The carried subtree keeps its previous `WorldTransform` until the end of the
step, then snaps to the new published poses at every interpolation fraction.

Use the same propagation operation after a successful scene refresh, before
the next system read or extraction, even on a frame with zero fixed steps.
The [incremental compiler](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0022-incremental-scene-compilation.md) retains
ownership of authored edges. A rejected scene update retains the published
poses. Call `scene::publish_transforms(world)` once per completed batch on a bare
world or after using `Simulation::world_mut` between advances. Each call
advances the sample pair. Extraction reads only published hierarchy data.

The parent-first pass visits all participating nodes with an explicit stack.
`WorldTransform` uses sparse storage so publishing a derived pose leaves
camera query order intact. Unchanged outputs retain their ECS change tick.
See the [publication measurements](#publication-cost) for the traversal decision.

## Scene extraction

Emit each opted-in renderable once using its published matrix followed by its
optional `NodeMatrix`. A refreshed prop instance likewise postmultiplies its
instance offset onto the entity matrix. For an opted-in camera, transform the
local origin by the published matrix for its eye position and invert the rigid
pose formed by that position and the accumulated orientation for its view.
Use the existing first-camera-in-query-order rule across both pose sources.

Legacy cameras and renderables retain their world-space and physics
interpolation behavior. Physics continues to write world-space poses.
Driving a local hierarchy from a physics body requires game code to update
its local root before publication. Moving reference frames belong to
[#135](https://github.com/Manshooo/rgine/issues/135).

### Samples and discontinuities

Use `scene::presentation_pose(world, entity, alpha)` for the same object pose
as the renderer. It selects the published hierarchy first, then physics
samples with the legacy scale, then the plain legacy transform. Animated
props use that same pose as the base of their internal node hierarchy.

Each publication retains the previous and current **local** inputs and the
participating parent. At redraw, interpolate translation and scale linearly
and rotation by shortest-arc slerp before composing up the published chain.
This keeps an offset child on the parent's arc. Alpha zero gives the previous
sample, one the current sample. Paused frames use one. Sampling stops at a
stationary ancestor. Cost per sampled object scales with moving chain depth.

Spawn, spatial parent change and insertion of the one-shot
`ResetInterpolation` marker snap the affected branch to its current world
pose. A successful refresh snaps changed branches and preserves untouched
sample pairs, including on frames with no fixed update. A rejected refresh
does no publication. A game that teleports a robot should insert the marker
on its root before publication.

### Follow camera

Add `FollowCamera::new(target, eye_offset, damping)` alongside `Camera` and
its fallback transform. The target can be a child such as a robot's torso.
The desired center is its presentation origin plus `framing_offset`. Both
offsets use world axes. The eye looks back along the negative eye offset
with Y up, switching to Z up near vertical. A missing target, missing pose
or zero eye offset restores the camera's own view and clears tracking.
Reacquisition, a new target or a call to `FollowCamera::reset()` snaps on
the next extraction. For a short teleport, reset the controller as well as
the target's interpolation when both should snap.

The display owns the smoothed center. On redraw it closes a fraction
`1 - exp(-damping * elapsed_seconds)` of the remaining gap. A nonpositive
rate follows directly. Damping continues while paused against the current
target. Replay uses one step duration per presented sample. The headless
test checks agreement within 1e-5 world units for a fixed goal over 100 ms
split across five and ten redraws. A moving goal is sampled at display
cadence and can yield different camera paths with identical simulation poses.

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

Run the CPU snapshots, cadence checks, physics precedence and prop tests with
`cargo test --locked -p engine-app --lib --all-features`. The hierarchy tests
also compare all published nodes against independent ancestor products after
structural edits and refresh.

## Publication cost

Run the [timing fixture](../../crates/app/tests/transform_publication.rs) with
`cargo test --locked --release -p engine-app --test transform_publication -- --ignored --nocapture`.

Measured on 2026-12-13 with an AMD Ryzen 7 5700X, Windows 11 Pro x64,
rustc 1.100.0, Cargo release profile and default features. Each row uses
100 warmup and 1,000 timed publications on one thread. Only publication
is timed. The fixture edits Z translation before the timer starts. Sparse
edits affect every hundredth non-root node. Depth counts the root as one.
Visits count the nodes composed per publication and equal the node count.

| Shape | Depth | Nodes visited | Edits per publication | Median (µs) | p95 (µs) |
| --- | ---: | ---: | --- | ---: | ---: |
| Chain | 1,024 | 1,024 | 0 | 190.2 | 266.0 |
| Chain | 1,024 | 1,024 | 11 children | 204.6 | 287.5 |
| Chain | 1,024 | 1,024 | 1 root | 203.7 | 277.2 |
| Forest | 2 | 4,096 | 0 | 586.4 | 761.8 |
| Forest | 2 | 4,096 | 36 children | 589.9 | 764.1 |
| Forest | 2 | 4,096 | 512 roots | 664.7 | 796.6 |
| Colony | 3 | 1,900 | 0 | 279.2 | 404.7 |
| Colony | 3 | 1,900 | 16 children | 284.9 | 392.3 |
| Colony | 3 | 1,900 | 250 agent roots | 303.5 | 431.0 |

The forest has seven children per root. The colony has 100 buildings of
four nodes each and 250 agents with a root, torso and four attached parts.
Moving all agents affects 1,500 of 1,900 nodes. The measured p95 for this
case is 0.431 ms, about 2.6% of a 60 Hz tick. Keep full traversal for now.
Skipping branches would require tracking arbitrary component writes, edge
changes, removals and history that must settle on the next publication.
Revisit if larger stationary worlds make this pass a significant share of
the measured tick. These results exclude scene extraction and rendering.
