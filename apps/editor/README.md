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

The **Viewport** shows a cube for each `rgine.level_node` in the open scene.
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

Place project assets in the project's `assets/` directory. An existing
`assets/` directory next to the scene takes precedence. An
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

Register an authored struct with `register_reflect` and its stable `SceneTypeName`.
The inspector uses the reflected declaration order, display names, tooltips, and
numeric ranges. Text, booleans, 32- and 64-bit numbers, and three-component
`f32` tuples have shared value editors. A custom serde type can use
`inspector::register_ron` to opt into RON editing with typed validation.

See the [editor checks](../../docs/phase-5-exit.md) for the current authoring
workflow and startup verification.

## Open and play a project

For a 3D Platformer created from an [installed SDK](../launcher/README.md#use-an-installed-sdk),
open it through the launcher and press **Play**. The editor runs the configured
build command in the project directory and shows its output in **Console**.
A successful build starts the game. Fix any compiler or linker errors shown
in the Console and press **Play** again. To package the saved project, choose
**Systems → Development tools → Package game** and enter a new output directory.

Build the sample game and open the first project from the workspace root.

```sh
cargo build --locked -p engine-app --example project_game
cargo run --locked -p engine-editor -- apps/editor/projects/racer/project.ron
```

Choose a node. In the Inspector, **+ Vehicle** attaches the component to
a new node. Edit **stride**, save and reopen. Press **Play** and use Space
in the game window to advance. **Stop** in the editor closes the game.
Open `apps/editor/projects/puzzle/project.ron` in the same editor. Its
**Tile** component controls how far the piece rotates on Space.

A version-one manifest may include an `editor` section. See the
[racing project](projects/racer/project.ron) for the schema. Component and
property names are stable persistence keys. Defaults support Number, Bool
and Text. A component edit is one undoable operation. **Systems → Project
launch** writes settings to the manifest on Apply. A new executable or
argument list takes effect on the next Play. The initial scene takes effect
when reopening the project. A scene can also be opened directly inside
its project directory. New level retains the open project's registry.

Play first runs `editor.tools["build"]` when configured. It then runs the
configured executable in the project directory, passing its
arguments followed by the absolute path of a temporary RON snapshot.
A native game reads `engine_scene::CompiledScene<engine_scene::project::PlayNode>`
with the authoring feature disabled and instantiates its own world. Use an
executable path relative to the manifest or an absolute path. For custom
Cargo target directories update the sample executable path accordingly.

Set `standalone: true` inside `editor.play` for an executable that loads its
own level. Play runs it with its configured arguments and Stop terminates
the process. Scene snapshot reload is available to snapshot-based games.
See [ADR 0047](../../docs/adr/0047-standalone-play.md).

See the [capability map and migration notes](CAPABILITIES.md) and
[project contract](../../docs/adr/0041-project-editor-contract.md).

## Create a primitive

Select a parent or clear the hierarchy selection to create a root.
Open **Systems → Create primitive** and choose Cube, Plane, Cylinder or Sphere.
The new node is selected. One Undo removes the whole node and Redo restores
the same ID. Edit local translation, XYZW quaternion, scale and linear RGBA
tint in the inspector. Clear the selection to see the tint without the
orange selection highlight. Save and reopen the scene normally.

**Add collider to new primitives** starts off. Turning it on adds a solid
collider to each subsequent creation. Changing it leaves existing nodes
and scene history unchanged. In the inspector, set **Collider sensor** to
true for overlaps only, false for solid contact, or clear the field to
remove collision. A rejected creation leaves the selection and Redo intact.

The editor stores the preference as a RON boolean in
`rgine/editor/primitive-colliders.ron` under `%APPDATA%` on Windows,
then `XDG_CONFIG_HOME` or `$HOME/.config` elsewhere. A missing or unreadable
file defaults to off. A failed write leaves the previous setting active.

The editor writes an explicit shape on each `rgine.primitive` node. A missing
or unknown shape reports the node ID in preview and Play. The editor
composes local poses up to the nearest world-space level node. Play receives
the resolved matrix and tint in `PlayNode.primitive`. Custom game components
and glTF mesh references on existing nodes keep their own data.
See the [primitive contract](../../docs/adr/0038-authored-primitive-nodes.md).

## Author and run subsystems

Select a node and open **Systems**. The rendering and physics panels offer
typed RON values with editable examples. Game UI accepts rgine widget XML
and CSS. Input accepts a physical key name such as `KeyE`. Clearing a
setting removes it from the node. Node edits use the scene's Undo history.
The samples use one active camera, one directional light and one binding
for their Advance action. Custom Play hosts read the optional settings
from `PlayNode::systems` and install their own systems.

The racer's Asset Browser includes a dynamic track marker prefab and a WAV
clip. Click the prefab to instantiate it under the selected parent, or clear
selection first to place a root. Use **Audio** to assign and audition a WAV.
Desktop audition uses System.Media.SoundPlayer on Windows, afplay on macOS
and aplay on Linux. The sample game reports the assigned clip in Console.

**Development tools** offers mesh cooking, UI hot reload, profiling and
build. Build and profile use the project's `editor.tools` entries. Each
command runs in the project directory. A bare executable name uses PATH.
An argument equal to `"{snapshot}"` receives the current Play snapshot path.
The hot reload button publishes a replacement snapshot named `reload.ron`
beside the Play snapshot. The sample host applies its UI layouts and styles
as a group and keeps the running simulation.

The [capability map](CAPABILITIES.md) includes steps for each panel. To
exercise the native Play, UI reload and profile check on a desktop GPU, build
the sample as above and run:

```sh
cargo test --locked -p engine-editor native_racer_contact_ui_reload_and_frame_capture -- --ignored
```
