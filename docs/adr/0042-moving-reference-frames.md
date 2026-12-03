# ADR 0042: Moving reference frames for planetary surface poses

- Status: Proposed
- Date: 2026-12-03
- Issue: [#134](https://github.com/Manshooo/rgine/issues/134)

## Context

In Arcanists a landing pad stays fixed on a rotating planet while the camera
can follow another planet. Switching the expedition from one frame to another
must preserve its position and attitude at the instant of the switch. Kilima's
roughly 1,000 cells around the equator give a gameplay scale for judging a
position error. [Arcanists milestone plan](../post-mvp-arcanists.md)

## Decision

A simulation pose carries a frame ID, a position in metres and a unit
quaternion mapping object-local axes into that frame. Use right-handed axes,
active rotations, radians and double precision throughout the conversion.
Each system has one star-centred root with fixed axes. Each body has a frame
at its centre with axes that rotate with its surface. Identify it by its
stable simulation body ID within the system. Reloading a scene or selecting
a different camera preserves those IDs. An unknown ID or a conversion between
unrelated roots is an error. Surface attachments retain their body-local pose.

Evaluate all frame origins, orientations and input poses at one explicit
game instant. Tick zero is the initial state. For a completed fixed tick
`n`, elapsed game time is `n * fixed_step_duration` from that epoch. A
conversion reads one snapshot and never advances the clock. Two switches on
the same tick therefore use the same body poses, including during catch-up.
The [fixed-step runner](../../crates/app/src/simulation.rs) supplies the step
index and duration. Clock and pause policy belong to [#137](https://github.com/Manshooo/rgine/issues/137).

Let `O_F` be frame F's origin in star coordinates and `Q_F` its rotation
into star axes at that tick. For the star these are zero and identity.
For a pose `(p, q)` in F, convert to G as follows. Quaternion products apply
the right operand first, and `rotate(Q, v)` rotates a column vector.

```text
p_star = O_F + rotate(Q_F, p)          q_star = Q_F * q
p_G = rotate(inverse(Q_G), p_star - O_G)
q_G = normalize(inverse(Q_G) * q_star)
```

A frame switch replaces the frame ID, position and orientation together.
Scale belongs to mesh or scene transforms. An ECS parent can introduce scale
or shear, so using its affine inverse to switch planets would change the
meaning of a metre. The scene hierarchy continues to compose visual parts
within their local scene. [ADR 0037](0037-runtime-transform-hierarchies.md)

### Camera-relative extraction

At scene extraction, evaluate the eye and visible objects at the same tick.
Choose the camera's frame as the common frame. Express each object there,
subtract the eye position in double precision, then narrow the displacement
and object orientation to the renderer's single-precision model transform.
Apply the inverse eye orientation in the view matrix, with zero eye
translation. The camera looks along local negative Z. This applies the eye
offset once and preserves small offsets near the landing pad. Writing
star-space positions into single-precision scene transforms before
subtraction can lose a whole cell. The render snapshot is disposable and
the headless simulation keeps its frame-local poses. [Current scene extraction](../../crates/app/src/scene.rs)

## Precision experiment for #134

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
pass/fail. These limits are proposed acceptance thresholds. The executable
experiment and its measurements are the remaining deliverables in #134.

## Consequences

Headless systems and scene extraction can share one conversion contract.
Arcanists supplies the prescribed motion and chooses the active camera.
Runtime integration and repeated-switch tests follow in [#135](https://github.com/Manshooo/rgine/issues/135).
Keeping only an absolute single-precision pose would simplify extraction,
but at 10¹⁰ m adjacent binary32 coordinates are already 1,024 m apart. A
camera-relative simulation origin would make camera changes rewrite colony
state. Keeping each colony in its body's frame avoids that dependency.
