# Editor capability map

| Capability | Verification in the editor or project interface |
| --- | --- |
| Scenes and hierarchy | Add a child, rename, reparent, save and reopen. Compare its UUID. |
| Project types | Open the racer fixture and add Vehicle to a node. Switch to puzzle and add Tile. Edit a number, undo, redo and reopen. |
| Transform and mesh rendering | Set position, rotation and scale with the Inspector or gizmo. Assign a glTF mesh and pick it in the viewport. |
| Assets and diagnostics | Refresh Assets, move a referenced mesh with its sidecar, and reopen. Remove the mesh and inspect its GUID in Console. |
| Project launch | Open **Systems → Project launch** and change the initial scene, executable or argument list. Reopen the project to load the chosen initial scene. |
| Prefabs | In the racer project click `marker.prefab.ron` in Assets. Override its root name or position in the Inspector. Save and reopen. Play resolves the source by GUID and applies the override. Clearing an override restores inheritance. |
| Cameras, lights and materials | Select Camera, Sun or Vehicle in the racer hierarchy. Edit its lens, directional light or PBR surface in **Systems → Rendering** and inspect the game window in Play. |
| Visual primitives | Select a parent, use **Systems → Create primitive**, edit its local pose and tint, then save, reopen and run Play. |
| Automatic primitive colliders | Toggle **Add collider to new primitives** under **Systems → Create primitive**. Create one sphere in each mode. Undo and redo the second creation, then reopen and compare the two sensor fields. |
| Bodies and colliders | Select Track and edit its box half-extents in **Physics**. Place the marker prefab above the track. Watch the marker fall and inspect the contact in Console. |
| Game UI and input | Select Vehicle and edit its layout XML and stylesheet in **Game UI**. Change the action key to `KeyE` in **Input**. Start Play and press E to drive. |
| Audio | Select a level node, open **Audio**, assign `start.wav` and click **Audition**. Save, reopen and audition again. The scene stores the GUID and Play receives the resolved source path. |
| Game logic and diagnostics | Set Vehicle's stride in **Game logic**, then drive in Play. Console streams game and tool output and records exit status. |
| Development tools | Cook glTF sources into `.rgine/cooked`. During Play, change the layout and click **Hot reload game UI**. Console reports whether the sample applied it. **Build game** runs the manifest build command. **Profile game** captures 120 game frames into `.rgine/profile.json` in the sample project. |

## Older platformer levels

Shared level nodes keep the existing scene version, object IDs and GUIDs. For a legacy rgine.level_node with a platformer-specific kind, work on a copy. Register the corresponding gameplay component and fields in the project manifest. Replace the kind property on each affected node with a components entry, preserving its object key, parent, transform and mesh. Map each old role in the game's loader before opening the converted scene. Platformer template files using platformer.piece have their own schema and compiler.
