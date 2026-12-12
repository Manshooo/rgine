# ADR 0050. Runtime identities and game time

- Status: Accepted
- Date: 2026-12-12
- Issues: [#136](https://github.com/Manshooo/rgine/issues/136), [#137](https://github.com/Manshooo/rgine/issues/137)

## Context

A colony can continue to change while the camera visits another body. Its
buildings can come from compiled scenes and its robots can spawn at runtime.
A scene node index only identifies a node within one compiled asset. An ECS
entity only identifies a slot and generation within one world. A new world
can reuse both numbers.

## Decision

Keep one [`RuntimeObjects<T>`](../../crates/app/src/runtime.rs) resource per
simulation root. The application chooses a unique root namespace and the
record type. Insert bodies, compiled objects and generated objects once at
simulation spawn. Use the returned `RuntimeId` as an ECS component on each
disposable view entity. A body supplies its [frame ID](0042-moving-reference-frames.md)
through `RuntimeId::frame()`. Reserve local zero for the root and let the
store allocate the other names. Do not mix independently allocated names
in the same namespace.

For a compiled scene, allocate IDs in the initial `CompiledScene::instantiate`
callback and keep the records when the temporary world is dropped. Build
subsequent views from the live records. A second simulation spawn of the
same asset creates distinct objects. Removing a record retires its serial
for the rest of the run. Rebuilding a view never resets the store. The
application determines what happens to attachments when a body disappears.
A snapshot without that frame rejects further conversions.

### Game clock

The [runner](../../crates/app/src/simulation.rs) still processes input,
menus, capture and replay on each fixed step. `StepContext::index()` counts
these steps. After routing input it samples the `GamePaused` resource once.
A missing resource means running. A scheduled change affects the next step.
The platformer sets the resource from its existing keyboard, pointer and
touch actions. Headless drivers can call `Simulation::set_paused` before
advancing. Replay records input batches, so external pause commands must
be reproduced by the driver.

At tick zero `GameTime::elapsed` is zero. Each running step increments
`tick` and adds exactly one fixed duration before executing the schedule.
Use `App::add_game_system` for per-tick work. Custom stages can check
`StepContext::is_paused()`. Physics skips paused steps. The renderer uses
the latest completed physics pose throughout the pause.

For batched work, subtract the previous processed `game_time().elapsed`
from the current value and move the cursor to the current value once.
Detailed and distant systems therefore use the same interval. For example,
with 10 ms steps and a cap of three, a 96 ms frame from an empty accumulator
runs 30 ms of game time, drops six whole steps and retains 6 ms. The next
4 ms completes one more step. While paused the runner keeps processing
input at that cadence. Both game counters stay fixed until resume.

Desktop focus loss cancels held input. Only an explicit pause freezes game
time in an active window. Platform suspension separately stops the window
loop. Runtime save and restore belong to [#140](https://github.com/Manshooo/rgine/issues/140).

## Verification

```sh
cargo test --locked -p engine-app --test runtime_views --test fixed_step
cargo test --locked -p engine-app --features physics --test fixed_physics
cargo test --locked -p engine-app --lib desktop_focus_loss
cargo test --locked -p platformer-3d pausing_mid_jump
```

The [view test](../../crates/app/tests/runtime_views.rs) compares A → B → A
with a headless run at ticks 5, 10 and 15. It checks the compiled landing
cell, the generated robot, their local poses and identities, and stale IDs
after slot reuse. The runner test injects the same cancellation emitted by
the Windows backend and replays the pause inputs.

A local Windows x64 check on 2026-12-12 released keyboard focus from the
running app window, waited 20 fixed steps, paused for ten steps, resumed
and restored focus. The per-tick and batched counters both read 16 at focus
loss, 36 before and after the pause and 46 ten steps after resume.
