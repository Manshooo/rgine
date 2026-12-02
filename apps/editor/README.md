# rgine Editor

```sh
cargo run --locked -p engine-editor
cargo run --locked -p engine-editor -- path/to/level.scene.ron
```

The initial scene registry supports `rgine.level_node`. Start an empty level
with **New level**. Use **Add root**, select a row, and use **Add child** to
build a hierarchy. **Rename** (F2) assigns the selected node a name. Press
Escape or click empty space in the hierarchy to clear the selection.

To reparent a node, select it and click **Move**, then click its new parent
or choose **Move to root**. Choosing a descendant reports a cycle and keeps
the pending move active, so you can choose a different parent or cancel.
**Delete** removes the selected node and its subtree after confirmation.

Use **Save** and enter a new `.scene.ron` path. Saving again writes to the
open file. **Open** accepts a scene path. Reopening the current file keeps
the selection when its object still exists. The selected UUID is shown
below the hierarchy. The editor asks before discarding unsaved edits.

The **Viewport** shows the open scene using cubes for nodes without a mesh.
It reframes on hierarchy edits and window resize. Older nodes with only a
name appear in a grid ordered by object ID. A node can also specify a
world-space `"position": (x, y, z)` property in the scene file. The editor
preserves that property when saving.

Click a cube to select its node in the hierarchy. The selected cube turns
amber when chosen in either view. Click the viewport background to clear the
selection. While moving a node, you can also pick its new parent in the viewport.

The **Inspector** lists the selected node's reflected fields. Click a row to
edit it and press Enter or **Apply** to commit one Truth journal entry.
Use plain text for **Name** and a tuple such as `(3, 0, -2)` for **Position**.
Unset fields show **Unset**. Invalid input keeps the editor open and preserves
the previous authored value. Escape cancels the edit.

Place project assets in an `assets/` directory next to the scene file. An
untitled scene uses `assets/` in the working directory. **Assets** lists source
paths and their stable GUIDs. Keep the generated `.meta` sidecars with their
sources so references survive moving or renaming files.

Click **Mesh** in the Inspector to choose a static `.gltf` or `.glb` asset.
The scene stores its GUID. **Clear mesh** restores the default cube. The
**Console** identifies a broken mesh reference by object, property, and GUID.
Choose a replacement from the Inspector or restore the file and click
**Refresh** in the Asset Browser to update the viewport and diagnostics.

Select an object and choose **Move**, **Rotate**, or **Scale** in the Viewport
toolbar. Drag a colored axis handle and release to commit the transform. Escape
restores the preview and leaves the journal untouched. Rotation is in degrees
and scale factors are positive. The Inspector also accepts these values.

**Undo** (Ctrl+Z) and **Redo** (Ctrl+Y) apply to hierarchy operations, Inspector
changes, and gizmo drags in the same order. Each completed drag is one edit.

Set **Level role** in the Inspector to create a playable platformer. A level
needs exactly one `Start`, a `Platform` to stand on, and at least one
`Coin` and `Checkpoint`. `Decoration` is the default and supports optional
meshes. `Group` provides a hierarchy node without visible geometry.
Click **Play**, move with A/D or the arrow keys, and jump with Space. **Stop**
or Escape returns to the editor. Each launch starts with every coin in place.
See the [Phase 5 exit workflow](../../docs/phase-5-exit.md) for example values.

Register an authored struct with `register_reflect` and its stable `SceneTypeName`.
The inspector uses the reflected declaration order, display names, tooltips, and
numeric ranges. Text, booleans, 32- and 64-bit numbers, and three-component
`f32` tuples have shared value editors. A custom serde type can use
`inspector::register_ron` to opt into RON editing with typed validation.

The CI fixture warms the 960 × 630 preview with 64 cubes, then commits
32 position changes through the inspector. It checks transformation publication
and requires the 95th percentile from Enter to the updated viewport scene
to stay under 16 ms. The measurement ends when the scene is ready for rendering.

```sh
cargo test --locked -p engine-editor inspector_viewport_latency -- --ignored --nocapture
```
