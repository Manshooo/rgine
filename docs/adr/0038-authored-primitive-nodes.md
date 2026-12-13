# ADR 0038: Authored primitive nodes for greybox scenes

- Status: Accepted
- Date: 2026-12-02
- Issue: [#167](https://github.com/Manshooo/rgine/issues/167)

## Context

A scene describes a particular arrangement of objects, their hierarchy,
properties and prefab placements. A prefab is a reusable authored hierarchy.
Each placement can override individual properties while inheriting the rest.

Signal Run defines pose and color fields in its game schema and maps colored
nodes to cube meshes at load time. Platformer fixtures and editor blockouts
need the same geometry. A game still owns the meaning of a spawn marker and
can choose how to draw an entity when its gameplay state changes.

## Authored contract

Register one opt-in reflected scene type, `rgine.primitive`, version 1.
Each row is an independently overridable prefab property. Defaults apply
when a property is absent after prefab resolution.

| Property | Authored value | Default |
| --- | --- | --- |
| `shape` | Case-sensitive string: `cube`, `plane`, `cylinder`, or `sphere` | `"cube"` |
| `translation` | Three finite f32 values, in parent-local units | `(0, 0, 0)` |
| `rotation` | Four finite f32 quaternion components in x, y, z, w order | `(0, 0, 0, 1)` |
| `scale` | Three finite f32 multipliers on the mesh's native axes | `(1, 1, 1)` |
| `tint` | Four linear RGBA f32 values in the inclusive range 0 to 1 | `(1, 1, 1, 1)` |

Zero and negative scale are valid. Normalize a nonzero rotation during
lowering and reject the zero quaternion. Pass tint directly to the opaque
renderable's color field. Alpha does not select a blending mode.
Reject unknown shapes, malformed values and out-of-range components.
Report the resolved object's UUID, property name and reason, including for
an invalid placement override. An invalid supplied value fails compilation.

## Compilation and runtime ownership

`engine-scene` owns the serializable primitive payload: a symbolic shape
enum, local translation, unit rotation, scale and linear tint. Its
`authoring` feature supplies the reflected schema, registration helper and
lowering function. A build tool registers the primitive and its game types
in one `TypeRegistry`, loads the scene and prefab sources with it, then
resolves placements before compiling the resulting Truth.
[ADR 0020](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0020-prefab-placements.md)

The game chooses the payload type for `CompiledScene<T>`. For example, its
enum can contain `Primitive(PrimitiveSpawn)` and `Marker(GameMarker)`.
The game's lowering callback dispatches on the registered type, delegates
primitive nodes to the built-in lowerer and handles game types itself. At
load time its install callback matches the same enum, delegates primitive
installation and receives the marker data and the existing entity lookup
for its own components. This uses the hierarchy and reference resolution
already defined by [ADR 0019](https://github.com/Manshooo/rgine/blob/de1bfd007f15602e1f42f108a45273d981f6722c/docs/adr/0019-compiled-scene-runtime.md).

`engine-app` supplies the primitive installer through an opt-in dependency
on runtime-only `engine-scene`. A shipped game can decode the same payload
and call the installer with scene authoring and hot reload disabled.
The scene crate needs no renderer dependency. The cooked artifact stores
neither mesh buffers nor process-local keys.

The installer resolves each shape through the active `MeshRegistry`. On
first use in that registry, insert the corresponding existing constructor
(`Mesh::cube`, `Mesh::plane`, `Mesh::cylinder` or `Mesh::sphere`) and retain
the key for subsequent instances. Registry ownership matters because a
`MeshKey` is valid only in the registry that issued it. Install a
`Renderable` with that key and tint and a `LocalTransform` on the entity
already allocated by the loader. A spatial prefab root provides its own
local pose. Inherited poses depend on
[ADR 0037](0037-runtime-transform-hierarchies.md) and
[#166](https://github.com/Manshooo/rgine/issues/166).

## Calling the API

In the build tool, keep the key returned by `register_primitives(&mut registry)`.
After [resolving linked sources](0039-linked-prefab-game-scene-reload.md#using-the-loader),
dispatch on `node.type_key()`. For the primitive key, call
`lower_primitive(id, node)` and wrap the result in the game's spawn enum.
`PrimitiveError` exposes the resolved ID, field and reason. It converts to
`SceneIssue` for live diagnostics. Other keys go to the game's own lowerer.

In the game, set `default-features = false` for `engine-scene` and enable
only `primitives` for `engine-app` when no other app feature is needed.
Deserialize `CompiledScene<Spawn>`. In the primitive arm of the instantiation
callback, call `install_primitive(world, entity, &mut meshes, spawn)`. Use
that same registry to run the scene. The helper returns false for a stale
handle. To assemble components separately, use `primitive_components`.
The [mixed scene test](../../crates/app/src/scene/primitive/tests.rs)
shows both callbacks and checks the cooked file against the authoring output.

## Verification

Run the last command separately so Cargo cannot unify the runtime build
with a workspace member that enables authoring.

```sh
cargo test -p engine-scene --test primitives
cargo test -p engine-app --features hot-reload --lib scene::primitive
cargo test -p engine-app --no-default-features --features primitives --lib scene::primitive
```

- Cook a prefab with a translated game-defined root, a primitive child and
  a game marker sibling. Place it twice and override one child's tint.
  Load the artifact in a separate build with scene authoring disabled.
  Check the extracted draw objects' mesh keys, composed matrices and
  individual colors. Query both markers and verify their game data.
- Exercise all four shapes and a node with every property omitted. Check
  that repeated shapes share a key and a fresh registry resolves its own
  keys. Compare default pose and tint with the table above.
- Compile fixtures with an unknown shape, a malformed translation, a zero
  rotation, a non-finite scale and a tint override outside the range.
  Assert that each error names the affected object and property.

## Optional collision geometry

The visual installation path leaves physics untouched. Games and editor
tools call the same function with the complete local-to-world matrix after
hierarchy propagation. For example, with engine-physics and engine-scene,

```rust
use engine_core::glam::Mat4;
use engine_physics::{Collider, primitive_collider};
use engine_scene::PrimitiveShape;

fn standalone(shape: PrimitiveShape, world: Mat4) -> Result<Collider, &'static str> {
    let (data, pose) = primitive_collider(shape, world, false)?;
    Collider::from_project(data, pose)
}
```

Insert the returned component on the entity. For a rigid body created at
the returned pose, pass `PhysicsPose::default()` as the collider offset.
Set the last helper argument to true for a sensor. Dimensions are already
in world units. Never apply the transform scale a second time.

Let X, Y and Z be the lengths of the three world matrix basis vectors.
The collider center is the transformed mesh origin in all cases.

| Mesh | Dimensions | Supported scale |
| --- | --- | --- |
| Cube | Box half-extents (X/2, Y/2, Z/2) | Independent axes |
| Plane | Box half-extents (X/2, 0.005, Z/2) | Independent axes. The slab extends 0.005 on each side of the XZ surface regardless of Y scale. |
| Cylinder | Local Y axis, half-height Y/2, radius X/2 | X and Z must match |
| Sphere | Radius X/2 | All three must match |

Mirroring preserves these symmetric shapes. Flip one basis vector when
necessary to recover a proper rotation. The normalized basis must be
orthogonal within 1e-5 and matching lengths use a relative tolerance of
1e-5. Rotating under a nonuniform parent can introduce shear. Reject it,
projective or non-finite matrices, collapsed axes, and half-lengths outside
the positive normal f32 range before calling `Collider::new`. Visual-only
nodes retain the full affine matrix.

The renderer test `primitive_colliders_match_mesh_vertices` projects every
mesh vertex into the collider frame for identity and scaled poses.

## Project Play snapshots

`PlayNode` extends the version 1 compiled node payload. It retains the fields
of `ProjectNode` and adds an optional primitive. Scenes without primitives
omit this field on write. Existing custom hosts can continue to read their
original payload. To display primitive nodes, deserialize
`CompiledScene<PlayNode>` and handle `PlayPrimitive` first. Its world matrix
uses four columns and already includes parent transforms. The native
`project_game` host splits the rigid pose from the residual linear map for
rendering. This preserves shear on visual-only nodes.

A primitive's optional `ProjectCollider` stores a sensor flag and one of
Box { half_extents }, Sphere { radius } or CylinderY { half_height, radius }.
The host checks this data against the shared helper before installing
physics. Levels using `NodeSystems.collider` retain their original
`BoxCollider` encoding. Read these half-extents directly in world units
regardless of the visual scale. For a body the collider uses an identity
offset. For standalone geometry it uses the world pose.

These are additive changes under ADR 0005. No migration or rewrite of old
files is needed. The fixture in `crates/app/examples/project_game/legacy-box.ron`
exercises the older reader, a save and reopen, and a physics step.

## Editor creation and persistence

The editor uses the same reflected type and lowerer. Its inspector supports
an optional name and project components. The editor requires an explicit
shape so a damaged project reports the affected UUID. Game lowerers keep
the original default cube. A missing `collider_sensor` property means visual
only. False requests a solid and true requests a sensor. The game installer
still creates only visual components.

The [per-user preference](../../apps/editor/README.md#create-a-primitive)
applies only to future creations. At creation the new local pose is identity.
Validate the resolved parent transform before committing a collider request.
Truth records the shape and optional sensor flag as one creation. Undo retains
the full node for redo. Recompute dimensions for preview and snapshot export
from the current transform, including edits after creation. Unsupported edits
produce a diagnostic before Play.

Run the following tests from the repository root.

```sh
cargo test --locked -p engine-physics -p engine-render --lib primitive
cargo test --locked -p engine-editor primitive
cargo test --locked -p engine-app --features physics --example `project_game`
```
