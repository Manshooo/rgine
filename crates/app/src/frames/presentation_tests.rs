use std::num::NonZeroU32;

use engine_core::glam::{Mat4, Vec3};
use engine_ecs::{ChildOf, Entity};
use engine_platform::Commands;

use super::*;
use crate::{
    App, FixedStep, Runner,
    scene::{
        Camera, FollowCamera, LocalTransform, Mesh, Renderable, ResetInterpolation, Transform,
        WorldTransform,
    },
};

const STEP: Duration = Duration::from_millis(20);

fn fixture(damping: f32) -> (App, MeshRegistry, Entity, Entity, Entity) {
    let mut app = App::new().with_fixed_step(FixedStep::new(STEP, NonZeroU32::new(4).unwrap()));
    let mut meshes = MeshRegistry::default();
    let world = app.world_mut();
    let root = world.spawn_empty();
    world.insert(root, LocalTransform::default()).unwrap();
    let part = world.spawn_empty();
    world
        .insert(
            part,
            LocalTransform {
                translation: Vec3::X,
                ..Default::default()
            },
        )
        .unwrap();
    world.add_relation::<ChildOf>(part, root).unwrap();
    world
        .insert(
            part,
            Renderable {
                mesh: meshes.insert(Mesh::cube()),
                color: [1.; 4],
            },
        )
        .unwrap();
    let camera = world.spawn_empty();
    world.insert(camera, Camera::default()).unwrap();
    world.insert(camera, Transform::default()).unwrap();
    let mut follow = FollowCamera::new(part, Vec3::Z * 4., damping);
    follow.framing_offset = Vec3::Y;
    world.insert(camera, follow).unwrap();
    (app, meshes, root, part, camera)
}

fn runner(mut app: App, meshes: MeshRegistry) -> Runner<'static> {
    let frames = app.scene_frames(meshes, [0.; 4]);
    let mut runner = Runner::new(app);
    runner.frames = Some(frames);
    runner
}

fn snapshot<'a>(runner: &'a Runner<'_>) -> &'a Scene {
    &runner
        .frames
        .as_ref()
        .unwrap()
        .scene
        .as_ref()
        .unwrap()
        .snapshot
}

fn eye(runner: &Runner<'_>) -> Vec3 {
    snapshot(runner)
        .camera
        .unwrap()
        .view
        .inverse()
        .w_axis
        .truncate()
}

#[test]
fn display_cadence_pause_and_zero_step_redraw_leave_the_same_fixed_trajectory() {
    fn run(interval: Duration) -> Vec<Mat4> {
        let (mut app, meshes, root, part, _) = fixture(8.);
        app.insert_resource(Vec::<Mat4>::new());
        app.add_game_system(move |world, _, _, _| {
            world
                .query::<&mut LocalTransform>()
                .get_mut(root)
                .unwrap()
                .translation
                .x += 1.;
        });
        app.add_system(move |world, _, context, _| {
            context
                .resources_mut()
                .get_mut::<Vec<Mat4>>()
                .unwrap()
                .push(world.get::<WorldTransform>(part).unwrap().matrix);
        });
        let mut runner = runner(app, meshes);
        let mut commands = Commands::default();
        assert_eq!(eye(&runner), Vec3::new(1., 1., 4.));
        let mut elapsed = Duration::ZERO;
        let mut center = 1.;
        while elapsed < STEP * 5 {
            runner
                .simulation
                .set_paused(elapsed >= STEP * 2 && elapsed < STEP * 3);
            runner.advance_frame(interval, true, &mut commands);
            elapsed += interval;
            let t = elapsed.as_secs_f32() / STEP.as_secs_f32();
            let x = if t < 1. {
                1.
            } else if t < 3. {
                t
            } else if t < 4. {
                3.
            } else {
                t - 1.
            };
            center = x + (center - x) * (-8. * interval.as_secs_f32()).exp();
            assert!(eye(&runner).abs_diff_eq(Vec3::new(center, 1., 4.), 1e-5));
            assert!((snapshot(&runner).objects[0].transform.w_axis.x - x).abs() < 1e-5);
        }
        runner
            .simulation
            .resources()
            .get::<Vec<Mat4>>()
            .unwrap()
            .clone()
    }
    let slow = run(STEP / 2);
    assert_eq!(slow, run(STEP / 4));
    assert_eq!(
        slow.iter().map(|p| p.w_axis.x).collect::<Vec<_>>(),
        [1., 2., 3., 3., 4.]
    );
}

#[test]
fn damping_uses_display_time_and_snaps_on_reset_loss_and_target_change() {
    fn run(parts: u32) -> Vec3 {
        let (mut app, meshes, root, part, camera) = fixture(4.);
        app.add_system(move |world, commands, step, _| match step.index() {
            6 => {
                world
                    .query::<&mut LocalTransform>()
                    .get_mut(root)
                    .unwrap()
                    .translation
                    .x = 10.01;
                commands.insert(root, ResetInterpolation);
                world
                    .query::<&mut FollowCamera>()
                    .get_mut(camera)
                    .unwrap()
                    .reset();
            }
            7 => commands.despawn(part),
            8 => {
                world
                    .query::<&mut FollowCamera>()
                    .get_mut(camera)
                    .unwrap()
                    .target = root
            }
            9 => {
                world
                    .query::<&mut FollowCamera>()
                    .get_mut(camera)
                    .unwrap()
                    .target = camera
            }
            _ => {}
        });
        let mut runner = runner(app, meshes);
        let mut commands = Commands::default();
        runner.refresh = Some(Box::new(move |world, _| {
            world.get_mut::<LocalTransform>(root).unwrap().translation.x = 10.;
            true
        }));
        runner.advance_frame(Duration::ZERO, true, &mut commands);
        runner.refresh = None;
        for _ in 0..parts {
            let dt = STEP * 5 / parts;
            runner.advance_frame(dt / 2, false, &mut commands);
            runner.advance_frame(dt / 2, true, &mut commands);
        }
        let damped = eye(&runner);
        assert!((damped.x - (11. - 10. * (-0.4_f32).exp())).abs() < 1e-5);
        for expected in [
            Vec3::new(11.01, 1., 4.),
            Vec3::ZERO,
            Vec3::new(10.01, 1., 4.),
            Vec3::new(0., 1., 4.),
        ] {
            runner.advance_frame(STEP, true, &mut commands);
            assert!(eye(&runner).abs_diff_eq(expected, 1e-5));
        }
        damped
    }
    assert!(run(5).abs_diff_eq(run(10), 1e-5));
}

#[test]
fn zero_step_refresh_commits_or_retains_both_samples() {
    let (mut app, meshes, root, part, _) = fixture(0.);
    app.add_system(move |_, commands, _, _| {
        commands.insert(
            root,
            LocalTransform {
                translation: Vec3::X * 2.,
                ..Default::default()
            },
        );
    });
    let mut runner = runner(app, meshes);
    let mut commands = Commands::default();
    runner.advance_frame(STEP, true, &mut commands);
    let before = *runner
        .simulation
        .world()
        .get::<WorldTransform>(part)
        .unwrap();
    runner.refresh = Some(Box::new(|_, _| false));
    runner.advance_frame(STEP / 2, true, &mut commands);
    assert_eq!(
        *runner
            .simulation
            .world()
            .get::<WorldTransform>(part)
            .unwrap(),
        before
    );
    assert_eq!(eye(&runner).x, 2.);
    runner.refresh = Some(Box::new(move |world, _| {
        world.get_mut::<LocalTransform>(root).unwrap().translation.x = 8.;
        true
    }));
    runner.advance_frame(Duration::ZERO, true, &mut commands);
    assert_eq!(runner.simulation.game_time().tick, 1);
    assert_eq!(eye(&runner).x, 9.);
    assert_eq!(snapshot(&runner).objects[0].transform.w_axis.x, 9.);
    assert_eq!(
        runner
            .simulation
            .world()
            .get::<WorldTransform>(part)
            .unwrap()
            .matrix
            .w_axis
            .x,
        9.
    );
}

#[cfg(feature = "physics")]
#[test]
fn hierarchy_overrides_physics_once_and_removal_restores_interpolation() {
    use crate::physics::{
        BodyKind, Collider, ColliderShape, KinematicMotion, PhysicsInterpolation, PhysicsPlugin,
        PhysicsPose, RigidBody,
    };
    use crate::scene::{presentation_pose, publish_transforms};

    let (app, meshes, root, part, _) = fixture(0.);
    let mut app = app.add_plugin(PhysicsPlugin::default());
    let world = app.world_mut();
    world.insert(part, Transform::default()).unwrap();
    world
        .insert(
            part,
            RigidBody::new(BodyKind::Kinematic, PhysicsPose::default()),
        )
        .unwrap();
    world
        .insert(
            part,
            Collider::new(ColliderShape::Sphere(0.25), PhysicsPose::default(), false),
        )
        .unwrap();
    world.insert(part, KinematicMotion::default()).unwrap();
    world.insert(part, PhysicsInterpolation::default()).unwrap();
    app.add_system(move |world, _, _, _| {
        world
            .query::<&mut KinematicMotion>()
            .get_mut(part)
            .unwrap()
            .request_translation(Vec3::X);
        world
            .query::<&mut LocalTransform>()
            .get_mut(root)
            .unwrap()
            .translation
            .x += 4.;
    });
    let mut runner = runner(app, meshes);
    let mut commands = Commands::default();
    runner.advance_frame(STEP * 2 + STEP / 2, true, &mut commands);
    assert_eq!(snapshot(&runner).objects.len(), 1);
    assert_eq!(snapshot(&runner).objects[0].transform.w_axis.x, 7.);
    assert_eq!(eye(&runner).x, 7.);
    let world = runner.simulation.world_mut();
    for alpha in [0., 0.5, 1.] {
        assert_eq!(
            presentation_pose(world, part, alpha)
                .unwrap()
                .matrix
                .w_axis
                .x,
            5. + 4. * alpha
        );
    }
    world.remove::<LocalTransform>(part);
    publish_transforms(world);
    for alpha in [0., 0.5, 1.] {
        assert_eq!(
            presentation_pose(world, part, alpha)
                .unwrap()
                .matrix
                .w_axis
                .x,
            1. + alpha
        );
    }
}
