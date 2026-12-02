# ADR 0040: Isolated Play World for authored levels

- Status: Withdrawn. [#193](https://github.com/Manshooo/rgine/issues/193) tracks a project-owned Play interface.
- Date: 2026-12-02
- Issues: [#99](https://github.com/Manshooo/rgine/issues/99), [#100](https://github.com/Manshooo/rgine/issues/100)

## Decision

The editor keeps authored objects and their IDs in its Truth document. An
editor level node can carry a mesh GUID, world-space position and Euler
rotation in degrees, positive scale factors, and a platformer role. Existing
levels can omit these fields. Position falls back to the editor's existing
grid placement, rotation to zero, scale to one and role to Decoration.
The hierarchy establishes authoring relationships. These legacy world-space
poses remain independent of the parent in accordance with
[ADR 0037](0037-runtime-transform-hierarchies.md).

Opening Play lowers the current Truth to the platformer's compiled spawn
data. The template's `hosted-play` feature exposes its existing fixed-step
simulation for the editor to drive from the viewport. The editor resolves
glTF decorations before the first frame and adds their renderables to that
simulation. Authored gameplay roles use the platformer's procedural meshes
and collision shapes.

Each launch instantiates a new ECS world. It shares neither mutable state
nor history with the document. Stopping drops the simulation. The standalone
game uses its own build-time scene compiler and needs no editor dependency
or `hosted-play` feature. The editor is built as a workspace application
and uses the unpublished template from that workspace.

## Verification

The editor workflow test saves and reopens an edited level, collects a coin
in Play, and verifies that the next launch restores the coin and that the
authored file stays identical. The dependency check and budget commands are
in the [Phase 5 exit report](../phase-5-exit.md).
