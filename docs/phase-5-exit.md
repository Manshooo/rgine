# Phase 5 editor verification

Run the editor from the repository root with `cargo run --locked -p engine-editor`.
Create an empty level and add the following root nodes. Rename each node, then
use the Inspector to enter its level role, position, and scale. Press Escape
between nodes to clear the current selection before adding another root.

| Node | Level role | Position | Scale |
|---|---|---|---|
| Start | `Start` | `(-3, 0.47, 0)` | `(1, 1, 1)` |
| Floor | `Platform` | `(0, -0.5, 0)` | `(12, 1, 5)` |
| Gate | `Checkpoint` | `(3, 0.5, 0)` | `(0.8, 1, 0.8)` |
| Coin | `Coin` | `(-1, 0.47, 0)` | `(0.6, 0.6, 0.2)` |

1. Move the coin to `(-1.5, 0.47, 0)`. Undo and redo the edit, then save
   the level as `playable.scene.ron`.
2. Open the saved scene and verify the names, roles, and edited coin position.
3. Click **Play**, hold D until the HUD reads **1/1**, and press Escape.
4. Click **Play** again. The player starts at the start marker and the coin
   is back in the scene. The HUD begins at **0/1**.

`saved_level_reopens_and_plays_in_an_isolated_world` executes that workflow
through the document and game APIs. It compares the reopened Truth with the
saved RON, verifies that a referenced glTF decoration renders alongside the
platformer pieces, and checks that play changes leave the authored RON intact.
The asset browser regression test checks the diagnostic and recovery when
the referenced file disappears and returns with the same sidecar.

```sh
cargo test --locked -p engine-editor
cargo test --locked -p engine-editor inspector_viewport_latency -- --ignored --nocapture
cargo test --locked -p engine-editor play_entry_latency -- --ignored --nocapture
cargo build --locked -p engine-editor
```

The headless Play measurement covers Truth compilation, loading the isolated
simulation, and extracting the first renderable scene for 68 nodes. CI also
runs the editor under a virtual X11 display with the Vulkan software driver.
`--startup-check` requires under 3 seconds from program entry to the first
presented frame of an empty project. `--play-check` uses the four-node
[playable fixture](../apps/editor/tests/fixtures/playable.scene.ron) and
requires under 2 seconds from entering Play to presenting the first game frame.

## Release dependency boundary

The editor passes compiled spawn data to the platformer's runtime. The release
platformer obtains the same data format from its build step. The workspace
dependency check rejects a fixture that adds a runtime path from
`platformer-3d` through `engine-app` to `engine-editor`. Scene authoring for
the standalone game is enabled in its build dependencies. The editor selects
the template's `hosted-play` feature to drive the simulation in its viewport.

```sh
cargo xtask check-deps
cargo test --locked -p xtask the_release_game_rejects_a_runtime_edge_to_the_editor
cargo build --locked --release -p platformer-3d
```
