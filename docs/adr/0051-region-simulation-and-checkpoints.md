# ADR 0051. Regional simulation and runtime checkpoints

- Status: Accepted
- Date: 2026-12-12
- Issues: [#138](https://github.com/Manshooo/rgine/issues/138), [#139](https://github.com/Manshooo/rgine/issues/139), [#140](https://github.com/Manshooo/rgine/issues/140)

## Context

A colony can finish a delivery, start construction and earn a reward while
another body is visible. A player can also save between these events. The
engine must preserve the order of work across view changes, batching and
relaunch. Arcanists owns the economic rules and their aggregate equivalents.

## Decision

Keep a [`Regions<R, E>`](../../crates/app/src/runtime/regions.rs) alongside
the [fixed-step simulation](0050-runtime-identities-and-game-time.md).
Each record is a body with a stable runtime ID. One active ID selects the
detailed region and every other region uses interval updates. The game
chooses when to synchronize and how to represent a region and its events.

1. Advance the simulation. Pass its `game_time()` to `Regions::advance_to`
   at each point where the game needs consistent results. Use one tick for
   immediate feedback or batch many steps for independent background work.
   Only completed game ticks count, even during pause or catch-up.
2. For each segment `(after, through]`, the active region runs once per tick.
   Each distant region gets one interval call. Both methods must leave the
   same state, including fractional work. Keep interactions between regions
   in completion handlers. Region updates can run in creation order.
3. Synchronize before a player command, a view switch or a checkpoint.
   A switch only changes the active ID. Issuing more switches at the same
   tick consumes no time. Recreate disposable ECS views from these records.

### Completion order

For known deadlines, call `schedule` with a future tick. For a condition
such as a warehouse filling up, implement `Region::next_completion` to
predict the first crossing within the proposed interval. Its answer must
agree with the detailed model and remain stable under subdivision. Keep
the inputs to predictions in the region's saved state.

The earliest deadline or prediction ends the segment for **all** regions.
After updating to that tick, dispatch scheduled completions in insertion
order, then simultaneous predictions in region creation order. Predict
again after dispatch because a callback can change another region's rates.
Handlers may schedule new work for a later tick inside the original batch.
Apply immediate effects such as an objective reward in the same callback.
The engine consumes each queued item once. The game owns job uniqueness
and validation of its ledger.

### Checkpoint v1

[`Simulation::checkpoint`](../../crates/app/src/runtime/checkpoint.rs)
writes the line `rgine-regions-v1`, the decimal game schema version on its
own line, then one UTF-8 RON record. This is the initial runtime format.
The [v1 fixture](../../crates/app/tests/fixtures/regions-v1.save) pins its
representation. Authored project and scene formats are unchanged.

The record includes the fixed duration, completed game tick, pause flag,
ID namespace and allocation counter, active body, regions, queued events
in dispatch order and a shared game payload. The game supplies serializable
types for all three payloads. Store the bytes using the [atomic slot
API](0044-game-configuration-and-saves.md). Games own schema migrations.

`restore_checkpoint` checks both versions and the fixed duration, rebuilds
elapsed time from the tick count, checks references and pending deadlines,
then asks the game to validate the candidate. Only after success does it
replace the clock, regions and shared payload. Input recording and queued
input prevent replacement. Input indices, view entities, schedules, other
resources and wall-time remainders are outside the checkpoint. The live
runner starts a new wall-time sample on success. A failed load preserves
the current run.

## Verification

Run `cargo test --locked -p engine-app --test regions` on the current tree.
The game scenario moved to Arcanists. The following commands describe the
original measurements on [rgine 552e084](https://github.com/Manshooo/rgine/tree/552e0847c157ab67476b50a4c77354fb866fe679).

```sh
cargo test --locked -p engine-app --test regions --example two_colonies
cargo run --locked -p engine-app --example two_colonies
cargo run --locked -p engine-app --example two_colonies -- save
cargo run --locked -p engine-app --example two_colonies -- resume
```

The [example](https://github.com/Manshooo/rgine/blob/552e0847c157ab67476b50a4c77354fb866fe679/crates/app/examples/two_colonies/main.rs) uses a 10 ms
tick. With enough input and storage its two robots produce 300 and 360 units
in 60 seconds. Switching at tick 13 leaves 65 and 78 hundredths of a cycle.
During the next 5,987 ticks A needs one interval update, while B runs
11,974 individual robot updates. The [tests](https://github.com/Manshooo/rgine/blob/552e0847c157ab67476b50a4c77354fb866fe679/crates/app/examples/two_colonies/tests.rs)
also compare against an independent tick loop with depleted inputs and full
storage.

The ten-minute run leaves A at tick 13. The optional save on B at tick
6,013 writes `away.save` under game ID `rgine-two-colonies`. On resume the
delivery consumes one reservation at 12,000. Construction finishes at
30,000 and closes the objective for 50 credits. A needs three interval
updates through tick 60,013. Tests compare serialized gameplay state
after returning to A across different partitions, boundary switches and
reloads before delivery, during construction and after the reward.
