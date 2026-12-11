# Phase 7 stabilization

## Compatibility

CI compares generated snapshots with the checked-in files and applies the
release class in [release.json](compatibility/release.json) against the
pull request base. Keep the snapshots and their implementation in the same
change. Before 1.0, both fix-only and additive releases bump the third
number and the changelog records the distinction. An incompatible
release bumps the second number. From 1.0 onward, use the usual patch,
minor and major positions. [ADR 0005](adr/0005-compatibility-policy.md)

The Rust snapshot uses rustdoc for the engine library and macro crates with
all features on Windows x64. It includes plugin traits, signatures,
re-exports and explicit implementations. Review behavioral changes, default
values, feature combinations and APIs gated to other targets. The minor check
flags new members of existing traits and enums because downstream
implementations and exhaustive matches can depend on those types.

The schema snapshot reads the production Serde declarations for authored
scenes and prefabs, compiled scenes, Play payloads, project and SDK manifests,
package rules and asset metadata. It records field types, Serde attributes,
serialized variants and the explicit scene version values. The migration
tests verify that the archived version 1 authored scene migrates and
round-trips through the version 2 reader. Add a fixture for each supported
previous version, retain migrations for two subsequent minor cycles and at
least until the next major, and run project migrations via the CLI.

```powershell
rustup toolchain install nightly-2026-05-29 --profile minimal
cargo +stable install cargo-public-api --version 0.53.0 --locked
python .github/scripts/check-compatibility.py api --against origin/master
python .github/scripts/check-compatibility.py schema --against origin/master
```

Add `--update` when reviewing a baseline change. Commit the generated
output with the version and release class when the policy permits the
change. Update the changelog and review how existing callers and saved
projects behave. A breaking schema revision also needs a migration and an
archived fixture for the previous version.

## Packaged platformer and budgets

Run locally on a Windows desktop with the fixture windows visible or on
Linux with Vulkan and X11. Use a new output directory for each run.

```sh
python .github/scripts/check-phase7.py target/phase7-evidence
```

The local check packages the shipped platformer and runs deterministic input through the production render
loop. It checks the laid-out HUD and verifies movement, coin pickup, pause,
resume, a fall and respawn. The report records the revision, target, runner,
render backend and log for each operation. The output directory retains the
game, the measurements and the last successful replay step. CI measures the
incremental gameplay rebuild and warm glTF import and retains their logs
with the runner configuration.

| Budget | Measured interval |
| --- | --- |
| Inspector edit, 16 ms | Confirm a numeric position edit in a warmed editor through the first presented viewport frame containing that position. |
| Shader reload, 1 s | Replace the WGSL fixture and read its new color from the game window. |
| Asset reload, 2 s | Replace the external glTF buffer and read the changed marker pixels from the game window. |
| Enter Play, 2 s | Invoke Play in the editor with the packaged game ready and observe the game's first present in the editor's process log. |
| Gameplay rebuild, 10 s | Median of three title edits and incremental builds of the procedural-scene example. |
| Cold editor start, 3 s | Start a fresh editor process and present the first frame of an empty project. |
| Warm glTF import, 100 ms | Median of five cache hits for the 10,000-triangle fixture. |
