# ADR 0053. Rigid clips and orbital handoff

- Status: Accepted
- Date: 2026-12-13
- Milestone: [Post-MVP 4](https://github.com/Manshooo/rgine/milestone/13), #146–149

## Decision

The static glTF artifact keeps its existing format. For moving rigid parts,
`AnimatedProp::open` reads the same source buffers and walks the same scene
as the static importer. It retains nodes without meshes, bind transforms and
the mapping to mesh instances. A child inherits the sampled parent matrix.
Each mesh primitive uses its instance's matrix during scene extraction.

The supported channels are dense float translation, rotation and scale with
LINEAR or STEP interpolation. Rotations use shortest-arc quaternion slerp.
Keys outside the sampled time range hold their endpoint values. Unkeyed
properties return to the bind pose when a clip starts. Matrix nodes may be
static ancestors. Animated matrices, skins, morph targets, cubic splines and
compressed rotation accessors are outside this subset. Clips use source
indices and only channels targeting the selected scene affect their duration.

Register an `AnimationPlayer` once with the scene's mesh registry. Clone it
onto entities alongside their own `Transform`. Clones share geometry and
curves. Each owns its playback cursor, queue and matrix buffer. Call
`play` and `update` with `StepContext::game_time()` for a standalone clip.
The first update reaching the last key reports completion and holds that pose.

For a sequence, call `play_shots` once and `update_shots` with the current
`FrameSnapshot` on each tick. Each shot lasts one clip. Transitions carry
overshoot into the next clip. Endpoints are converted into the destination
frame at the current instant. The last sample has `handoff = true` once.
The game can feed its eye straight to the surface picker. Simulation and camera
time both stop on explicit pause. The game decides when to change active region.
A live window's `App::with_exit_condition` callback can collect a synchronized
checkpoint after catch-up and stop the loop.

## Packaged acceptance run

[orbital-fixture](../../apps/orbital-fixture/src/main.rs) is a scripted
consumer of the public APIs. Its unlock, shipping and reward rules are examples.
The detailed agents shuttle along precomputed paths. Each region tracks factory
cycles and trip progress with integer arithmetic. The distant callback advances
the same counters in bulk. The fixture keeps both grids in memory.

From the workspace root in PowerShell, choose a fresh package and save path.

```powershell
cargo test --locked -p engine-asset --test animated_prop
cargo test --locked -p orbital-fixture
cargo run --locked -p engine-cli -- package apps/orbital-fixture --target windows-x64 --out target/pm4/windows
$exe = 'target/pm4/windows/orbital-fixture.exe'
& $exe headless 42
& $exe window 42 target/pm4/windows/orbit-42.save
& $exe resume 42 target/pm4/windows/orbit-42.save
& $exe one 42
& $exe two 42
```

For the focus check, keep the window active until the second landing.
Switch away when the buildings appear on B and before tick 400. Check that
the console reports `input cancelled` and `focus_loss=Some(...)`. A run
with `None` only checks the scripted pauses. The window exits after saving.
The separate `resume` process restores B, compares the entire checkpoint
against a fresh run, returns to A, reconstructs reservations and advances
another 100 ticks. The reference stays on B so the two update modes must
agree on both regions.

Observed on Windows with seed 42 and a 20 ms step:

- A was temperate. A center ray picked cell 1691 at tick 30. Three three-cell
  plots and six workers populated the site. Stock and completed trips unlocked
  departure at tick 120. A became distant while the three one-second clips ran.
- The camera handed off once at tick 270. The moving ice planet B returned
  cell 4995 through focus, preview and confirmation, with placement at tick 299.
- A delivered at tick 330, built at 360 and awarded 50 credits at 361.
  Two pauses of 25 fixed steps held ticks 145 and 400. The initial packaged
  test observed Windows focus loss at tick 313. The final repack validated
  save and restart again with no focus event.
- The checkpoint on B matched at tick 475. At tick 575 A had 17 units in
  the first factory, one delivery, a completed building and 50 credits.
  The headless tests also cover seed 711.

## Local cost baseline

Windows 11 Pro build 26300, Ryzen 7 5700X, 32 GiB RAM, RTX 3060 driver
32.0.16.2147, rustc 1.100.0, packaged release x86_64-pc-windows-msvc.
DX12, bindless, Mailbox, 1280 × 720 Bgra8UnormSrgb. Both runs used seed 42,
100 factories and 250 agents per developed body. The view selects 32 factory
and 32 agent meshes plus the planet. The second region has no view.

The replay advances one tick per presentation, discards 100 warmup frames
and measures 600 samples. Values are **microseconds**. Present intervals
include scheduling and presentation overhead. Mailbox can replace queued
images before display. The numbers do not measure GPU execution or display
refresh. The region row times the whole scheduler call, including its one-tick
distant update in the paired run. Separate loops time individual callbacks
and a resident switch with ECS transforms rebound, excluding presentation,
asset loading and the cinematic. The interval microbenchmark spans 50 ticks.

| Configuration and measurement | p50 | p95 | p99 | Worst |
| --- | ---: | ---: | ---: | ---: |
| A, present interval | 472.1 | 701.8 | 1205.2 | 1953.5 |
| A + distant B, present interval | 430.7 | 710.2 | 1251.6 | 2329.6 |
| A, regions | 0.6 | 0.8 | 0.9 | 1.1 |
| A + distant B, regions | 1.0 | 1.3 | 1.4 | 1.7 |
| A, detailed tick | 0.3 | 0.5 | 0.5 | 6.0 |
| A + distant B, detailed tick | 0.3 | 0.4 | 0.5 | 0.6 |
| B, interval of 50 ticks | 0.3 | 0.4 | 0.5 | 0.8 |
| A ↔ B, resident switch | 4.2 | 6.4 | 6.8 | 26.9 |

The paired run added 0.4 µs to the median scheduler call. Frame medians
varied in the other direction. Repeat runs on an idle system before attributing
small differences to the distant simulation. The fixture excludes dynamic
path replanning and game-specific AI.
