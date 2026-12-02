# Editor capability map

| Capability | Verification in the editor or project interface |
| --- | --- |
| Scenes and hierarchy | Add a child, rename, reparent, save and reopen. Compare its UUID. |
| Project types | Open the racer fixture and add Vehicle to a node. Switch to puzzle and add Tile. Edit a number, undo, redo and reopen. |
| Transform and mesh rendering | Set position, rotation and scale with the Inspector or gizmo. Assign a glTF mesh and pick it in the viewport. |
| Assets and diagnostics | Refresh Assets, move a referenced mesh with its sidecar, and reopen. Remove the mesh and inspect its GUID in Console. |
| Project configuration and game systems | Open project.ron, press Play, use Space in the game window, Stop, and repeat. Edit launch arguments in the manifest and reopen. |
| Prefabs | Source links and overrides use engine-scene authoring. The generic Play compiler reports unresolved links. |
| Cameras, lighting, materials | The viewport frames the authoring scene. The game sets up its own camera, lights and materials in the Play executable. |
| Physics, input, game UI, audio and game logic | Register authored properties in the manifest. Game code maps them to ECS components and installs systems, action contexts, UI, audio and physics in its process. |
| Import, cooking, packaging, profiling and hot reload | Project tools and runtime APIs own these operations. The asset browser refreshes imported mesh sources. |

The panel work and its acceptance scenarios are tracked in [#195](https://github.com/Manshooo/rgine/issues/195).

## Older platformer levels

Shared level nodes keep the existing scene version, object IDs and GUIDs. For a legacy rgine.level_node with a platformer-specific kind, work on a copy. Register the corresponding gameplay component and fields in the project manifest. Replace the kind property on each affected node with a components entry, preserving its object key, parent, transform and mesh. Map each old role in the game's loader before opening the converted scene. Platformer template files using platformer.piece have their own schema and compiler.
