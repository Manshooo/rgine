//! ADR 0042 acceptance fixture. Exercises the renderer's real CPU extraction path.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::num::NonZeroU32;
use std::time::Duration;

use engine_core::glam::{DMat3, DQuat, DVec3};

use super::*;
use crate::{App, FixedStep, GameTime, reference::FrameId};

const STAR: FrameId = FrameId::root(1);
const A: FrameId = FrameId { root: 1, local: 1 };
const B: FrameId = FrameId { root: 1, local: 2 };
const RADIUS: f64 = 1_000.0;
const LIMIT: f64 = TAU * RADIUS / 1_000.0 / 1_000.0;

fn snapshot(time: GameTime) -> FrameSnapshot {
    let t = time.elapsed.as_secs_f64();
    let orbit = |r: f64, phase: f64| DVec3::new(phase.cos(), 0.0, phase.sin()) * r;
    FrameSnapshot::new(
        time,
        STAR.root,
        [
            (
                A,
                orbit(1e10, TAU * t / 400.0),
                DQuat::from_rotation_y(TAU * t / 80.0),
            ),
            (
                B,
                orbit(2e10, FRAC_PI_2 + TAU * t / 600.0),
                DQuat::from_rotation_x(TAU * t / 120.0),
            ),
        ],
    )
    .unwrap()
}

fn reference(tick: u64, frame: FrameId) -> (DVec3, DMat3) {
    if frame == A {
        return (
            DVec3::new(600.0, 800.0, 0.0),
            DMat3::from_cols(DVec3::Y, -DVec3::X, DVec3::Z),
        );
    }
    let key = format!("{tick},{},", if frame == STAR { "star" } else { "B" });
    let row = include_str!("../../tests/fixtures/two_body.csv")
        .lines()
        .find_map(|line| line.strip_prefix(&key))
        .unwrap();
    let mut values = row.split(',').map(|n| n.parse::<f64>().unwrap());
    let mut vector = || DVec3::from_array(std::array::from_fn(|_| values.next().unwrap()));
    (vector(), DMat3::from_cols(vector(), vector(), vector()))
}

// atan2 retains small angles lost by acos near identity. Basis vectors also
// make the comparison invariant to the sign of the input quaternion.
fn angle(actual: DQuat, expected: DMat3) -> f64 {
    let relative = expected.transpose() * DMat3::from_quat(actual);
    let [a, b, c] = [relative.x_axis, relative.y_axis, relative.z_axis];
    let skew = DVec3::new(b.z - c.y, c.x - a.z, a.y - b.x);
    skew.length().atan2(a.x + b.y + c.z - 1.0)
}

fn camera_error(frames: &FrameSnapshot, pad: Pose, frame: FrameId) -> f64 {
    let eye = frames
        .convert(
            Pose {
                position: pad.position + pad.orientation * DVec3::Z,
                ..pad
            },
            frame,
        )
        .unwrap();
    let camera = RelativeCamera::new(frames, eye).unwrap();
    let mut world = World::new();
    let viewer = world.spawn_empty();
    world.insert(viewer, Camera::default()).unwrap();
    world.insert(viewer, camera.eye()).unwrap();
    let entity = world.spawn_empty();
    world
        .insert(
            entity,
            Renderable {
                mesh: MeshRegistry::default().insert(Mesh::cube()),
                color: [1.0; 4],
            },
        )
        .unwrap();
    world
        .insert(entity, camera.object(pad, Vec3::ONE).unwrap())
        .unwrap();
    let scene = extract(&world);
    let view_model = scene.camera.unwrap().view * scene.objects[0].transform;
    view_model
        .transform_point3(Vec3::ZERO)
        .as_dvec3()
        .distance(-DVec3::Z)
}

#[derive(Default)]
struct Maximum(f64, u64, &'static str);

impl Maximum {
    fn check(&mut self, error: f64, limit: f64, tick: u64, leg: &'static str) {
        assert!(
            error <= limit,
            "tick {tick} {leg}: {error:e} exceeds {limit:e}"
        );
        if error > self.0 || self.2.is_empty() {
            *self = Self(error, tick, leg);
        }
    }

    fn report(&self, name: &str, unit: &str) {
        println!(
            "{name}: {:.9e} {unit} at tick {} ({})",
            self.0, self.1, self.2
        );
    }
}

#[test]
fn two_body_precision() {
    let pad = Pose {
        frame: A,
        position: DVec3::new(600.0, 800.0, 0.0),
        orientation: DQuat::from_rotation_z(FRAC_PI_2),
    };
    let mut sim = App::new()
        .with_fixed_step(FixedStep::new(
            Duration::from_secs(1),
            NonZeroU32::new(128).unwrap(),
        ))
        .into_simulation();
    let [mut position, mut rotation, mut camera, mut drift, mut spin] =
        std::array::from_fn(|_| Maximum::default());
    for tick in [0, 37, 100, 211] {
        sim.advance(Duration::from_secs(tick - sim.game_time().tick));
        let frames = snapshot(sim.game_time());
        assert_eq!(frames.time().tick, tick);
        let mut pose = pad;
        for (frame, leg) in [
            (STAR, "A-star"),
            (B, "star-B"),
            (STAR, "B-star"),
            (A, "star-A"),
        ] {
            pose = frames.convert(pose, frame).unwrap();
            let (centre, axes) = reference(tick, frame);
            assert_eq!(pose.frame, frame);
            position.check(pose.position.distance(centre), LIMIT, tick, leg);
            rotation.check(angle(pose.orientation, axes), LIMIT / RADIUS, tick, leg);
        }
        for (frame, leg) in [(A, "eye A"), (B, "eye B")] {
            camera.check(camera_error(&frames, pad, frame), LIMIT, tick, leg);
        }
        let other = frames.convert(Pose { frame: B, ..pad }, STAR).unwrap();
        assert!(other.position.distance(reference(tick, STAR).0) > 1e9);
        let ship = Pose {
            position: pad.position + DVec3::Z * tick as f64 * 3.25,
            orientation: DQuat::from_rotation_x(tick as f64 / 10.0),
            ..pad
        };
        let mut switched = ship;
        for _ in 0..128 {
            switched = frames
                .convert(frames.convert(switched, B).unwrap(), A)
                .unwrap();
            drift.check(
                switched.position.distance(ship.position),
                LIMIT,
                tick,
                "A-B-A",
            );
            spin.check(
                angle(switched.orientation, DMat3::from_quat(ship.orientation)),
                LIMIT / RADIUS,
                tick,
                "A-B-A",
            );
        }
        assert_eq!(sim.game_time(), frames.time());
    }
    position.report("pad position", "m");
    rotation.report("pad angle", "rad");
    camera.report("view centre", "m");
    drift.report("ship position", "m");
    spin.report("ship angle", "rad");
}
