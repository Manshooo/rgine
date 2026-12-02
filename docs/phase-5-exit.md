# Phase 5 editor checks

Run the editor from the repository root with `cargo run --locked -p engine-editor`.
Open an existing RON scene or create a new level.

1. Create a root and a child. Rename the child, then edit its position in the
   Inspector or drag a Viewport gizmo. Undo the edit and redo it.
2. Save the scene and reopen it. Check the hierarchy, names, stable object IDs,
   and the edited position.
3. Put a static glTF asset in an `assets/` directory next to the scene. Assign
   it using the Mesh field. Move the source file away, refresh the Asset Browser,
   and check the Console for the affected object, property, and GUID. Restore
   the file and refresh again.

```sh
cargo test --locked -p engine-editor
cargo xtask check-deps
cargo test --locked -p xtask the_release_game_rejects_a_runtime_edge_to_the_editor
cargo build --locked -p engine-editor
target/debug/engine-editor --startup-check
```

CI runs the startup command in a fresh process under a virtual X11 display
with a Vulkan software driver. The check requires the first presented frame
of an empty project within three seconds.

[Issue #193](https://github.com/Manshooo/rgine/issues/193) tracks project
integration and isolated Play for games. See the
[editor README](../apps/editor/README.md) for the current authoring workflow.
