# ADR 0052. Closed planetary surfaces and navigation

- Status: Accepted
- Date: 2026-12-12
- Milestone: [Post-MVP 3](https://github.com/Manshooo/rgine/milestone/12), #141–145

## Context

An orbital camera and a robot on the ground must agree on addresses even
when the visible meshes change. The Kilima fixture needs about 1,000 steps
around the equator. Footprints must work at patch boundaries. A job can
target a point between cell centers while new buildings change the route.

## Decision

Keep one [Surface](../../crates/app/src/surface.rs) per runtime body.
A cell address pairs its [runtime identity](0050-runtime-identities-and-game-time.md)
with a site index. Record the generator version, seed, frequency and radius
alongside the body's identity when reconstructing a world. Changing generation
parameters requires a new body identity. This change introduces no save format.

Generator v1 projects a subdivided icosahedron onto a sphere. Integer
barycentric weights weld shared edges and corners before projection.
The seed sets the longitude of the grid. Numbering follows face and row
order, independent of hash iteration. Sort neighbors around the local
normal, starting at the smallest index. Each triangle's outward normal
gives a spherical Voronoi corner. Twelve pentagons close the otherwise
hexagonal grid. Frequency n gives 10n² + 2 sites and, for even n, 5n
equatorial steps. The 20 face labels are available for partitioning.

Use the [same frame snapshot](0042-moving-reference-frames.md) for the
camera, mesh transforms and near-side ray intersection. Walk to the
neighbor with the largest increase in dot product to find a site. The
landing state remembers the focus while approaching and requires a fresh
matching hit on confirmation. Route HUD events first. Supply the game's
validity filter again on confirmation. A miss, an occupied cell or a
different highlighted address cannot commit a landing.

The game supplies an ordered footprint. Preview and reserve the same list.
Exclusive access to the surface serializes commits. Check all cells before
writing either the owner map or its reverse index. Release by owner.
Building shape, terrain rules, resources and job scheduling belong to the game.

A* uses spherical edge lengths and the direct arc to the destination
as a lower bound. Travel along arcs through the chosen sites and finish
inside the destination cell at the requested point. On occupancy changes,
check the current site and remaining waypoints before spending distance.
A blocked path triggers a new query from the current position. A blocked
current site, invalid target or failed search returns Unreachable. Replacing
an order returns Cancelled for the previous one. The model treats an agent
as a point and reserves static footprints only.

## Reproduction

Run `cargo test --locked -p engine-app --test surface` on the current tree.
The interactive prototype moved to Arcanists. The following commands describe
the original measurements on [rgine 552e084](https://github.com/Manshooo/rgine/tree/552e0847c157ab67476b50a4c77354fb866fe679).

```console
cargo test --locked -p engine-app --test surface --example planet_surface -- --nocapture
cargo run --locked -p engine-app --example planet_surface -- --replay
cargo run --locked -p engine-app --example planet_surface
```

The [tests](../../crates/app/tests/surface.rs) count 400,002 cells and
12 pentagons on seed 42, frequency 200, radius 160 m. Every neighbor
links back. A walk along the equator returns to its starting cell in
1,000 steps across 10 seams. The moving agent detours around a new
three-cell reservation on this grid and reaches an off-center work point.

The [example](https://github.com/Manshooo/rgine/blob/552e0847c157ab67476b50a4c77354fb866fe679/crates/app/examples/planet_surface/main.rs) rendered
240 frames locally on Windows at 1280 × 720. Each body gets 120 fixed
steps at approximately 60 Hz. Times below are zero-based within each pass.
At step 10 pick the marked seam on the moving body. Ease the camera over
90 steps from 1.4 radii above the sphere to 10 m. Hover at 105 and confirm
at 110. Both bodies rotate at 0.18 rad/s. A closed frequency-64 proxy
prevents subpixel borders from shimmering above 45 m. At close range
inset each cell by 4.5%. Only the original grid handles selection.

| Body, seed, frequency | Step 10 | Step 55 | Step 105 | Committed local indices |
| --- | ---: | ---: | ---: | --- |
| A, 42, 200 | 24,578 / 98,304 | 16,450 / 65,793 | 120,601 / 482,397 | 100, 99, 35250 |
| B, 43, 100 | 22,562 / 90,240 | 45,152 / 180,600 | 30,301 / 121,197 | 50, 49, 8875 |

Counts are submitted surface polygons / triangles after conservative
patch horizon culling. They exclude the dark core and marker spheres.
Both mesh resolutions are resident. The GPU clips individual triangles.

For interactive use, left click a region, then hover and click to place
one three-cell marker per body. Green indicates a valid preview. Orange
indicates the orbital target or a committed footprint. Right click returns
to orbit, Tab switches planets and the top-left button toggles body motion.
