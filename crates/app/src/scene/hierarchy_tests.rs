use std::{num::NonZeroU32, time::Duration};

use engine_ecs::{ChildOf, RelationError};
use engine_scene::CompiledScene;

use super::*;
use crate::{App, FixedStep};

fn local(translation: Vec3) -> LocalTransform {
    LocalTransform {
        translation,
        ..Default::default()
    }
}

fn spawn(world: &mut World, pose: LocalTransform, parent: Option<Entity>) -> Entity {
    let id = world.spawn_empty();
    world.insert(id, pose).unwrap();
    if let Some(parent) = parent {
        world.add_relation::<ChildOf>(id, parent).unwrap();
    }
    id
}

fn snapshot(world: &World, alpha: f32) -> Scene {
    let mut scene = Scene::default();
    extract_into(
        world,
        &mut scene,
        alpha,
        &mut FollowState::default(),
        Duration::ZERO,
    );
    scene
}

// Independent full traversal from the live inputs, including after failed edits.
fn verify(world: &World) {
    world.query::<&LocalTransform>().for_each(|entity, _| {
        let mut current = Some(entity);
        let mut matrix = Mat4::IDENTITY;
        let mut rotation = Quat::IDENTITY;
        while let Some(id) = current {
            let Some(pose) = world.get::<LocalTransform>(id) else {
                break;
            };
            matrix = Mat4::from_translation(pose.translation)
                * Mat4::from_quat(pose.rotation)
                * Mat4::from_scale(pose.scale)
                * matrix;
            rotation = pose.rotation * rotation;
            current = world.relation_targets::<ChildOf>(id).next();
        }
        let actual = world.get::<WorldTransform>(entity).unwrap();
        assert!(actual.matrix.abs_diff_eq(matrix, 1e-5));
        assert!(actual.orientation.dot(rotation).abs() > 0.99999);
    });
    world
        .query::<&WorldTransform>()
        .for_each(|id, _| assert!(world.get::<LocalTransform>(id).is_some()));
}

#[test]
fn compiled_hierarchy_interpolates_local_arcs_and_emits_each_offset_once() {
    let data: CompiledScene<u8> = serde_json::from_str(
        r#"{"schema_version":1,"nodes":[
        {"parent":null,"data":0},{"parent":0,"data":1},{"parent":1,"data":2}]}"#,
    )
    .unwrap();
    let mesh = MeshRegistry::default().insert(Mesh::cube());
    let offset = Mat4::from_translation(Vec3::Z);
    let mut ids = Vec::new();
    let mut world = data
        .instantiate(|world, id, &node, _| {
            ids.push(id);
            let pose = match node {
                0 => LocalTransform {
                    scale: Vec3::new(2., 5., 1.),
                    ..Default::default()
                },
                1 => LocalTransform {
                    rotation: Quat::from_rotation_z(0.6),
                    ..local(Vec3::X)
                },
                _ => {
                    world.insert(id, Camera::default()).unwrap();
                    world
                        .insert(
                            id,
                            Renderable {
                                mesh,
                                color: [1.; 4],
                            },
                        )
                        .unwrap();
                    world.insert(id, NodeMatrix(offset)).unwrap();
                    world
                        .insert(
                            id,
                            Transform {
                                translation: Vec3::splat(99.),
                                ..Default::default()
                            },
                        )
                        .unwrap();
                    local(Vec3::Y)
                }
            };
            world.insert(id, pose).unwrap();
            Ok::<_, ()>(())
        })
        .unwrap();
    publish_transforms(&mut world);
    let root = world.get_mut::<LocalTransform>(ids[0]).unwrap();
    root.rotation = Quat::from_rotation_y(1.4);
    root.translation = Vec3::Z * 5.;
    root.scale = Vec3::new(4., 5., 1.);
    publish_transforms(&mut world);
    verify(&world);
    for alpha in [0., 0.5, 1.] {
        let expected = Mat4::from_translation(Vec3::Z * 5. * alpha)
            * Mat4::from_rotation_y(1.4 * alpha)
            * Mat4::from_scale(Vec3::new(2. + 2. * alpha, 5., 1.))
            * Mat4::from_translation(Vec3::X)
            * Mat4::from_rotation_z(0.6)
            * Mat4::from_translation(Vec3::Y);
        assert!(expected.x_axis.dot(expected.y_axis).abs() > 0.1);
        let scene = snapshot(&world, alpha);
        assert_eq!(scene.objects.len(), 1);
        assert!(
            scene.objects[0]
                .transform
                .abs_diff_eq(expected * offset, 1e-5)
        );
        let eye = Mat4::from_translation(expected.w_axis.truncate())
            * Mat4::from_rotation_y(1.4 * alpha)
            * Mat4::from_rotation_z(0.6);
        assert!(scene.camera.unwrap().view.abs_diff_eq(eye.inverse(), 1e-5));
    }
    // Mirroring and collapsing a parent axis still leave the camera invertible.
    world.get_mut::<LocalTransform>(ids[0]).unwrap().scale = Vec3::new(-2., 0., 1.);
    publish_transforms(&mut world);
    verify(&world);
    // The grandchild's Y offset has an X component after the child rotates.
    let x = -2. * (1. - 0.6_f32.sin());
    let eye = Mat4::from_translation(Vec3::Z * 5.)
        * Mat4::from_rotation_y(1.4)
        * Mat4::from_translation(x * Vec3::X)
        * Mat4::from_rotation_z(0.6);
    assert!(
        extract(&world)
            .camera
            .unwrap()
            .view
            .abs_diff_eq(eye.inverse(), 1e-5)
    );
    world.remove::<LocalTransform>(ids[2]);
    assert_ne!(extract(&world).objects[0].transform.w_axis.x, 99.);
    publish_transforms(&mut world);
    assert_eq!(extract(&world).objects[0].transform.w_axis.x, 99.);
}

#[test]
fn spatial_reparent_uses_live_poses_and_rejects_lossy_or_cyclic_edits_atomically() {
    use ReparentPolicy::*;
    let mut world = World::new();
    let root = spawn(&mut world, local(Vec3::X), None);
    let child = spawn(
        &mut world,
        LocalTransform {
            rotation: Quat::from_rotation_z(0.4),
            scale: Vec3::new(-1., 0., 2.),
            ..local(Vec3::Y)
        },
        Some(root),
    );
    let other = spawn(&mut world, local(Vec3::Z), None);
    publish_transforms(&mut world);
    world.get_mut::<LocalTransform>(root).unwrap().translation *= 3.;
    world.get_mut::<LocalTransform>(other).unwrap().rotation = Quat::from_rotation_y(0.5);
    let expected = Mat4::from_translation(Vec3::new(3., 1., 0.))
        * Mat4::from_rotation_z(0.4)
        * Mat4::from_scale(Vec3::new(-1., 0., 2.));
    for parent in [Some(other), None, Some(root)] {
        let previous = *world.get::<WorldTransform>(child).unwrap();
        reparent(&mut world, child, parent, KeepWorld).unwrap();
        assert_eq!(world.relation_targets::<ChildOf>(child).next(), parent);
        assert_eq!(*world.get::<WorldTransform>(child).unwrap(), previous);
        publish_transforms(&mut world);
        verify(&world);
        let pose = world.get::<WorldTransform>(child).unwrap();
        assert!(pose.matrix.abs_diff_eq(expected, 1e-5));
        assert!(
            pose.orientation
                .abs_diff_eq(Quat::from_rotation_z(0.4), 1e-5)
        );
    }
    let before = *world.get::<LocalTransform>(child).unwrap();
    for (scale, error) in [
        (0., ReparentError::SingularParent),
        (2., ReparentError::Unrepresentable),
    ] {
        world.get_mut::<LocalTransform>(other).unwrap().scale.x = scale;
        assert_eq!(
            reparent(&mut world, child, Some(other), KeepWorld),
            Err(error)
        );
        assert_eq!(world.relation_targets::<ChildOf>(child).next(), Some(root));
        assert_eq!(*world.get::<LocalTransform>(child).unwrap(), before);
        publish_transforms(&mut world);
        verify(&world);
    }
    assert_eq!(
        reparent(&mut world, root, Some(child), KeepLocal),
        Err(ReparentError::Relation(RelationError::Cycle))
    );
    assert_eq!(world.relation_targets::<ChildOf>(root).next(), None);
    verify(&world);
    for parent in [None, Some(other), Some(root)] {
        reparent(&mut world, child, parent, KeepLocal).unwrap();
        assert_eq!(world.relation_targets::<ChildOf>(child).next(), parent);
        publish_transforms(&mut world);
        assert_eq!(*world.get::<LocalTransform>(child).unwrap(), before);
        verify(&world);
    }
}

#[test]
fn keep_world_rejects_a_cycle_and_inherited_singularity_without_moving_the_branch() {
    use ReparentPolicy::KeepWorld;
    let mut world = World::new();
    let root = spawn(&mut world, local(Vec3::X), None);
    let pose = local(Vec3::Y);
    let child = spawn(&mut world, pose, Some(root));
    let leaf = spawn(&mut world, local(Vec3::Z), Some(child));
    let collapsed = spawn(
        &mut world,
        LocalTransform {
            rotation: Quat::from_rotation_y(0.7),
            scale: Vec3::new(0., 1., 2.),
            ..Default::default()
        },
        None,
    );
    let target = spawn(
        &mut world,
        LocalTransform {
            rotation: Quat::from_rotation_x(0.3) * Quat::from_rotation_z(0.4),
            ..Default::default()
        },
        Some(collapsed),
    );
    publish_transforms(&mut world);
    let before = *world.get::<WorldTransform>(leaf).unwrap();
    for (parent, error) in [
        (leaf, ReparentError::Relation(RelationError::Cycle)),
        (target, ReparentError::SingularParent),
    ] {
        assert_eq!(
            reparent(&mut world, child, Some(parent), KeepWorld),
            Err(error)
        );
        assert_eq!(world.relation_targets::<ChildOf>(child).next(), Some(root));
        assert_eq!(*world.get::<LocalTransform>(child).unwrap(), pose);
        publish_transforms(&mut world);
        assert_eq!(*world.get::<WorldTransform>(leaf).unwrap(), before);
        verify(&world);
    }
}

#[test]
fn discontinuities_snap_only_the_changed_branch() {
    let mut world = World::new();
    let root = spawn(&mut world, local(Vec3::X), None);
    let child = spawn(&mut world, local(Vec3::Y), Some(root));
    let leaf = spawn(&mut world, local(Vec3::Z), Some(child));
    let other = spawn(&mut world, local(Vec3::ZERO), None);
    publish_transforms(&mut world);
    for i in 1..=6 {
        world
            .get_mut::<LocalTransform>(other)
            .unwrap()
            .translation
            .x += 1.;
        match i {
            1 => {
                world.insert(root, ResetInterpolation).unwrap();
                world.get_mut::<LocalTransform>(root).unwrap().translation.x += 0.01;
            }
            2 => {
                world.remove::<LocalTransform>(root);
            }
            3 => {
                world.insert(root, local(Vec3::X)).unwrap();
            }
            4 => {
                world.despawn(root);
            }
            5 => {
                world.add_relation::<ChildOf>(child, other).unwrap();
            }
            _ => {
                let new = spawn(&mut world, local(Vec3::Y), Some(other));
                world.add_relation::<ChildOf>(child, new).unwrap();
            }
        }
        publish_transforms(&mut world);
        verify(&world);
        assert!(world.get::<ResetInterpolation>(root).is_none());
        assert_eq!(
            presentation_pose(&world, leaf, 0.).unwrap(),
            presentation_pose(&world, leaf, 1.).unwrap()
        );
        assert_eq!(
            presentation_pose(&world, other, 0.5)
                .unwrap()
                .matrix
                .w_axis
                .x,
            i as f32 - 0.5
        );
    }
    world
        .get_mut::<LocalTransform>(child)
        .unwrap()
        .translation
        .y += 5.;
    refresh_transforms(&mut world);
    verify(&world);
    assert_eq!(
        presentation_pose(&world, leaf, 0.),
        presentation_pose(&world, leaf, 1.)
    );
    assert_eq!(
        presentation_pose(&world, other, 0.5)
            .unwrap()
            .matrix
            .w_axis
            .x,
        5.5
    );
}

#[test]
fn deferred_handoff_preserves_the_carried_camera_between_catch_up_steps() {
    use ReparentPolicy::KeepWorld;
    let step = Duration::from_millis(10);
    let mut app = App::new().with_fixed_step(FixedStep::new(step, NonZeroU32::new(2).unwrap()));
    let world = app.world_mut();
    let robot = spawn(world, local(Vec3::ZERO), None);
    let building = spawn(world, local(Vec3::ZERO), None);
    let cargo = spawn(world, local(Vec3::X), Some(robot));
    let camera = spawn(world, local(Vec3::Z), Some(cargo));
    world.insert(camera, Camera::default()).unwrap();

    let turn = Quat::from_rotation_y(0.6);
    let tilt = Quat::from_rotation_x(0.3);
    let scale = Vec3::new(-1., 2., 3.);
    let expected = Mat4::from_rotation_translation(turn, Vec3::X * 3.)
        * Mat4::from_scale_rotation_translation(scale, tilt, Vec3::Y);
    let eye = expected * Mat4::from_translation(Vec3::Z);
    let view = Mat4::from_rotation_translation(turn * tilt, eye.w_axis.truncate()).inverse();
    let check_handoff = move |world: &World, parent| {
        assert!(!world.contains(robot));
        assert_eq!(world.relation_targets::<ChildOf>(cargo).next(), parent);
        assert_eq!(
            world.relation_targets::<ChildOf>(camera).next(),
            Some(cargo)
        );
        verify(world);
        for alpha in [0., 0.5, 1.] {
            let object = presentation_pose(world, cargo, alpha).unwrap();
            assert!(object.matrix.abs_diff_eq(expected, 1e-5));
            let pose = presentation_pose(world, camera, alpha).unwrap();
            assert!(pose.matrix.abs_diff_eq(eye, 1e-5));
            assert!(pose.orientation.dot(turn * tilt).abs() > 0.99999);
            assert!(
                snapshot(world, alpha)
                    .camera
                    .unwrap()
                    .view
                    .abs_diff_eq(view, 1e-5)
            );
        }
    };

    app.add_system(move |world, commands, step, _| {
        if step.index() == 1 {
            let previous = *world.get::<WorldTransform>(cargo).unwrap();
            commands.insert(
                robot,
                LocalTransform {
                    rotation: turn,
                    ..local(Vec3::X * 3.)
                },
            );
            commands.insert(
                cargo,
                LocalTransform {
                    rotation: tilt,
                    scale,
                    ..local(Vec3::Y)
                },
            );
            commands.insert(
                building,
                LocalTransform {
                    rotation: Quat::from_rotation_z(0.4),
                    ..local(Vec3::Z * 2.)
                },
            );
            commands.edit(cargo, move |world, id| {
                reparent(world, id, Some(building), KeepWorld).unwrap();
                assert_eq!(*world.get::<WorldTransform>(id).unwrap(), previous);
            });
            commands.despawn(robot);
        } else {
            check_handoff(world, Some(building));
            commands.edit(cargo, |world, id| {
                reparent(world, id, None, KeepWorld).unwrap()
            });
        }
    });
    let mut sim = app.into_simulation();
    assert_eq!(sim.advance(step * 2), 2);
    check_handoff(sim.world(), None);
}

#[test]
fn setup_deferred_edges_catch_up_and_explicit_batches_publish_at_boundaries() {
    let step = Duration::from_millis(10);
    let mut app = App::new().with_fixed_step(FixedStep::new(step, NonZeroU32::new(3).unwrap()));
    let a = spawn(app.world_mut(), local(Vec3::X), None);
    let b = spawn(app.world_mut(), local(Vec3::X * 3.), None);
    let child = spawn(app.world_mut(), local(Vec3::X), Some(a));
    app.add_system(move |world, commands, step, _| {
        let x = if step.index() == 1 { 2. } else { 5. };
        assert_eq!(
            world.get::<WorldTransform>(child).unwrap().matrix.w_axis.x,
            x
        );
        commands.add_relation::<ChildOf>(child, b);
        commands.insert(child, local(Vec3::X * 2.));
    });
    let mut sim = app.into_simulation();
    assert_eq!(
        sim.world()
            .get::<WorldTransform>(child)
            .unwrap()
            .matrix
            .w_axis
            .x,
        2.
    );
    assert_eq!(sim.advance(step * 2), 2);
    sim.world_mut()
        .get_mut::<LocalTransform>(b)
        .unwrap()
        .translation
        .x = 7.;
    assert_eq!(
        presentation_pose(sim.world(), child, 1.)
            .unwrap()
            .matrix
            .w_axis
            .x,
        5.
    );
    publish_transforms(sim.world_mut());
    assert_eq!(
        presentation_pose(sim.world(), child, 1.)
            .unwrap()
            .matrix
            .w_axis
            .x,
        9.
    );
}

#[test]
fn first_camera_in_query_order_wins_across_pose_sources() {
    for legacy_first in [true, false] {
        let mut world = World::new();
        let parent = spawn(&mut world, local(Vec3::splat(5.)), None);
        for legacy in [legacy_first, !legacy_first] {
            let id = world.spawn_empty();
            world.insert(id, Camera::default()).unwrap();
            world.add_relation::<ChildOf>(id, parent).unwrap();
            if legacy {
                world.insert(id, Transform::default()).unwrap();
            } else {
                world.insert(id, LocalTransform::default()).unwrap();
            }
        }
        publish_transforms(&mut world);
        let view = extract(&world).camera.unwrap().view;
        assert_eq!(view.w_axis.x, if legacy_first { 0. } else { -5. });
    }
}

#[cfg(feature = "hot-reload")]
#[test]
fn prop_offsets_follow_the_published_matrix() {
    let mut world = World::new();
    let root = spawn(
        &mut world,
        LocalTransform {
            rotation: Quat::from_rotation_z(0.7),
            ..Default::default()
        },
        None,
    );
    let offset = Mat4::from_translation(Vec3::X);
    world
        .insert(
            root,
            crate::hot_reload::PropInstances(
                [SceneObject {
                    mesh: MeshRegistry::default().insert(Mesh::cube()),
                    transform: offset,
                    color: [1.; 4],
                }]
                .into(),
            ),
        )
        .unwrap();
    publish_transforms(&mut world);
    let scene = extract(&world);
    assert_eq!(scene.objects.len(), 1);
    assert!(
        scene.objects[0]
            .transform
            .abs_diff_eq(Mat4::from_rotation_z(0.7) * offset, 1e-5)
    );
}
