# ADR 0042: Rigid poses in moving reference frames

- Status: Accepted
- Date: 2026-12-03
- Issue: [#134](https://github.com/Manshooo/rgine/issues/134)

## Context

A pose can be local to a moving object. A crate at rest on a ferry keeps its
deck coordinates as the ferry turns. If a simulation starts tracking the
crate relative to the harbour, the coordinates change while its physical
position and orientation at that instant stay the same. The same operation
lets a camera on shore view the crate without changing its attachment.

## Decision

A simulation pose carries a frame ID, a position in metres and a unit
quaternion mapping object-local axes into that frame. Use right-handed axes,
active rotations, radians and double precision throughout the conversion.
Each collection of related frames shares a reference frame called its root.
The root alone is sufficient for a single-frame game. The application chooses
the root and defines the origin and axes of any additional moving frames.
The conversion needs only a stable frame ID and the frame's
rigid pose in the root at the requested instant. Frame IDs are scoped to
their root and survive scene reloads and camera changes. An unknown frame or
a conversion between unrelated roots is an error. An attachment keeps its
local pose as its frame moves.

Evaluate all frame origins, orientations and input poses at one explicit
game instant. Tick zero is the initial state. For a completed fixed tick
`n`, elapsed game time is `n * fixed_step_duration` from that epoch. A
conversion reads one snapshot and never advances the clock. Two switches on
the same tick therefore use the same frame poses, including during catch-up.
The [fixed-step runner](../../crates/app/src/simulation.rs) supplies the game
tick and elapsed duration through `game_time()`. The input step index can
advance during a pause. [ADR 0050](0050-runtime-identities-and-game-time.md)

Let `O_F` be frame F's origin in root coordinates and `Q_F` its rotation
into root axes at that tick. For the root these are zero and identity.
For a pose `(p, q)` in F, convert to G as follows. Quaternion products apply
the right operand first, and `rotate(Q, v)` rotates a column vector.

```text
p_root = O_F + rotate(Q_F, p)          q_root = Q_F * q
p_G = rotate(inverse(Q_G), p_root - O_G)
q_G = normalize(inverse(Q_G) * q_root)
```

A frame switch replaces the frame ID, position and orientation together.
Scale belongs to mesh or scene transforms. An ECS parent can introduce scale
or shear, so using its affine inverse to switch frames could change the
meaning of a metre. The scene hierarchy continues to compose visual parts
within their local scene. [ADR 0037](0037-runtime-transform-hierarchies.md)

### Camera-relative extraction

At scene extraction, evaluate the eye and visible objects at the same tick.
Choose the camera's frame as the common frame. Express each object there,
subtract the eye position in double precision, then narrow the displacement
and object orientation to the renderer's single-precision model transform.
Apply the inverse eye orientation in the view matrix, with zero eye
translation. The camera looks along local negative Z. This applies the eye
offset once and preserves small displacements near the camera. Rounding
large root-space coordinates before subtraction can erase the separation
between nearby objects. The render snapshot is disposable and
the headless simulation keeps its frame-local poses. [Current scene extraction](../../crates/app/src/scene.rs)

## Example and precision experiment for #134

In the Arcanists example, choose the star as the root and attach a frame to
the centre and rotating axes of each planet. A landing pad keeps its pose in
that planet's frame. Kilima's roughly 1,000 equatorial cells supply a local
length scale for this experiment. [Arcanists milestone plan](../post-mvp-arcanists.md)

Use a headless fixture with two spherical bodies of radius 1,000 m. The
synthetic radius gives metre-scale cells, and the large orbital radii stress
cancellation when converting back to a surface. Use a one-second fixed step.
At elapsed time `t` in seconds prescribe the following motions in star axes.
Angles follow the right-hand rule.

| Body | Star-space centre (m) | Orbital phase | Body-to-star rotation |
| --- | --- | --- | --- |
| A | `10^10 (cos a, 0, sin a)` | `a = 2πt/400` | `Ry(2πt/80)` |
| B | `2×10^10 (cos b, 0, sin b)` | `b = π/2 + 2πt/600` | `Rx(2πt/120)` |

Fix the landing pad on A at `(600, 800, 0) m` with attitude `Rz(π/2)`.
At ticks 0, 37, 100 and 211, take the pad pose through A → star → B → star → A
without advancing time. Check each intermediate pose as well as the final
one. For example, at tick zero the expected B position is
`(10,000,000,600, 800, −20,000,000,000) m` and its attitude is `Rz(π/2)`.
The other ticks exercise different spin axes and non-cardinal orbital phases.

Generate the expected positions and rotated basis vectors independently
from the prescribed sine and cosine functions, using scalar rotation matrices
and higher-precision arithmetic. Compare against these references in each
destination frame. A reversed rotation can cancel on a round trip, so the
intermediate reference checks are required. Also extract a camera in the
pad's orientation one metre along its local +Z. The expected view-space pad
centre is `(0, 0, −1) m` even when the eye is expressed in B at the same tick.

Use the equatorial arc spacing `s = 2π × 1,000 m / 1,000 ≈ 6.283 m`.
Budget one thousandth of a cell per checked pose. The maximum Euclidean
position error must be at most `s/1,000 ≈ 0.006283 m`. For orientation use
the shortest relative rotation angle, treating opposite quaternion signs as
equal. Require `angle ≤ s/(1,000 × radius) ≈ 6.283 × 10⁻⁶ rad`, so a point
one radius from the origin moves by at most the same budget. Apply the
position bound also to the near-camera check after narrowing. Report the
observed maxima with tick and conversion leg, units, fixture command and
pass/fail. These limits apply to this fixture.

### Measurements

Run the [headless experiment](../../crates/app/src/scene/two_body.rs) from
the repository root. The test consumes checked-in reference rows.

```sh
cargo test --locked -p engine-app --lib two_body_precision -- --nocapture
```

All checks passed on Windows x64 on 2026-12-12. Each maximum covers ticks
0, 37, 100 and 211. The camera check uses the extracted view and model
matrices after conversion to single precision.

| Quantity | Worst error | Tick | Leg |
| --- | ---: | ---: | --- |
| Pad position | 5.722356331 × 10⁻⁶ m | 211 | B → star |
| Pad orientation | 6.329057182 × 10⁻¹⁶ rad | 211 | star → B |
| View-space centre | 2.396436859 × 10⁻⁶ m | 37 | eye in B |
| Ship position over 128 round trips | 5.433572591 × 10⁻⁴ m | 211 | A → B → A |
| Ship orientation over 128 round trips | 7.406111315 × 10⁻¹⁶ rad | 211 | A → B → A |

Run `python crates/app/tests/fixtures/two_body.py` to regenerate the
[reference data](../../crates/app/tests/fixtures/two_body.csv). The
[generator](../../crates/app/tests/fixtures/two_body.py) uses 64-digit
decimal arithmetic, Taylor series and scalar rotation matrices. Each row
contains the tick, destination, centre and three rotated basis vectors
rounded to binary64. The test derives the shortest angle from the skew
part and trace of the relative rotation matrix.

## Consequences

Headless systems and scene extraction can share one conversion contract.
Applications supply frame poses and choose the active camera. Motion can
come from gameplay, physics or an authored trajectory.
[FrameSnapshot](../../crates/app/src/reference.rs) implements the conversion.
[RelativeCamera](../../crates/app/src/scene.rs) builds the matching ECS
transforms for the eye and visible meshes.
Keeping only an absolute single-precision pose would simplify extraction,
but at 10¹⁰ m adjacent binary32 coordinates are already 1,024 m apart. A
camera-relative simulation origin would make camera changes rewrite simulation
poses. Keeping attachments in their own frames avoids that dependency.
