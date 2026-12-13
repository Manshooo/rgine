use super::*;
use engine_app::platform::{Commands, Input, InputEvent, InputTimestamp};
use std::time::Duration;

#[test]
fn rebound_key_drives_vehicle_with_authored_stride() {
    let scene = ron::from_str(
        r#"(schema_version:1,nodes:[(parent:None,data:(
        id:"vehicle", components:{"Vehicle":{"stride":Number(1.25)}}, systems:(input:Some("KeyE")),
    ))])"#,
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (app, _) = prepare_game(&scene, "racer", &dir.path().join("play.ron")).unwrap();
    let mut sim = app.into_simulation();
    let mut ids = Vec::new();
    Commands::default().create_windows(&[WindowDesc::default()], &mut ids);
    for (key, expected) in [(KeyCode::Space, 0.0), (KeyCode::KeyE, 1.25)] {
        sim.queue_input([InputEvent {
            window: ids[0],
            timestamp: InputTimestamp::Received(Duration::ZERO),
            input: Input::Key {
                key: PhysicalKey::Code(key),
                pressed: true,
                repeat: false,
            },
        }]);
        assert_eq!(sim.advance(Duration::from_nanos(16_666_667)), 1);
        let mut positions = Vec::new();
        sim.world()
            .query::<(&Control, &Transform)>()
            .for_each(|_, (_, t)| positions.push(t.translation.x));
        assert_eq!(positions, [expected]);
    }
}

use engine_physics::ColliderShape;
use engine_scene::PrimitiveShape;

#[test]
fn old_project_box_round_trips_without_rescaling_or_losing_sensor() {
    let old = include_str!("legacy-box.ron");
    let scene: CompiledScene<PlayNode> = ron::from_str(old).unwrap();
    let saved = ron::to_string(&scene).unwrap();
    assert!(!saved.contains("primitive"));
    let _: CompiledScene<engine_scene::project::ProjectNode> = ron::from_str(&saved).unwrap();
    for source in [old, &saved] {
        let (app, _) = prepare_game(
            &ron::from_str(source).unwrap(),
            "racer",
            Path::new("play.ron"),
        )
        .unwrap();
        let mut sim = app.into_simulation();
        sim.advance(Duration::from_nanos(16_666_667));
        let mut count = 0;
        sim.world().query::<(&Collider, &RigidBody)>().for_each(|_, (collider, _)| {
            assert!(matches!(collider.shape(), ColliderShape::Cuboid(v) if v == Vec3::new(2.,0.25,3.)));
            assert!(collider.is_sensor());
            assert_eq!(collider.pose(),PhysicsPose::default());
            count += 1;
        });
        assert_eq!(count, 1);
    }
}

fn primitive_scene(shape: PrimitiveShape, collider: &str) -> CompiledScene<PlayNode> {
    ron::from_str(&format!(
        r#"(schema_version:1,nodes:[(parent:None,data:(
        id:"test",components:{{}},primitive:Some((
            shape:{shape:?},tint:(0.2,0.4,0.7,1.0),
            world:((0,2,0,0),(-2,0,0,0),(0,0,2,0),(3,4,5,1)),
            collider:{collider},
        ))
    ))])"#
    ))
    .unwrap()
}

#[test]
fn primitive_play_installs_world_geometry_once_and_steps_physics() {
    use PrimitiveShape::*;
    for (shape, geometry) in [
        (Cube, "Box(half_extents:(1,1,1))"),
        (Plane, "Box(half_extents:(1,0.005,1))"),
        (Cylinder, "CylinderY(half_height:1,radius:1)"),
        (Sphere, "Sphere(radius:1)"),
    ] {
        for enabled in [false, true] {
            let data = if enabled {
                format!("Some((geometry:{geometry},sensor:true))")
            } else {
                "None".into()
            };
            let scene = primitive_scene(shape, &data);
            let (app, mut meshes) = prepare_game(&scene, "puzzle", Path::new("play.ron")).unwrap();
            let mut sim = app.into_simulation();
            assert_eq!(sim.advance(Duration::from_nanos(16_666_667)), 1);
            let mut count = 0;
            sim.world()
                .query::<(&Renderable, &Transform, &NodeMatrix)>()
                .for_each(|id, (render, t, residual)| {
                    count += 1;
                    assert_eq!(render.mesh, meshes.primitive(shape));
                    assert_eq!(render.color, [0.2, 0.4, 0.7, 1.]);
                    let world =
                        Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation)
                            * residual.0;
                    assert!(
                        world
                            .transform_point3(Vec3::X)
                            .abs_diff_eq(Vec3::new(3., 6., 5.), 1e-5)
                    );
                    assert!(
                        world
                            .transform_point3(Vec3::Y)
                            .abs_diff_eq(Vec3::new(1., 4., 5.), 1e-5)
                    );
                    let collider = sim.world().get::<Collider>(id);
                    assert_eq!(collider.is_some(), enabled);
                    if let Some(c) = collider {
                        assert!(c.is_sensor());
                        assert_eq!(c.pose().translation, Vec3::new(3., 4., 5.));
                        assert!((c.pose().rotation * Vec3::Y).abs_diff_eq(Vec3::NEG_X, 1e-5));
                        match (shape, c.shape()) {
                            (Cube, ColliderShape::Cuboid(h)) => assert_eq!(h, Vec3::ONE),
                            (Plane, ColliderShape::Cuboid(h)) => {
                                assert_eq!(h, Vec3::new(1., 0.005, 1.))
                            }
                            (
                                Cylinder,
                                ColliderShape::CylinderY {
                                    half_height,
                                    radius,
                                },
                            ) => assert_eq!((half_height, radius), (1., 1.)),
                            (Sphere, ColliderShape::Sphere(r)) => assert_eq!(r, 1.),
                            _ => panic!("unexpected collider"),
                        }
                    }
                });
            assert_eq!(count, 1);
        }
    }
}

#[test]
fn primitive_play_rejects_invalid_or_mismatched_snapshot_before_installation() {
    for geometry in [
        "Sphere(radius:0)",
        "Sphere(radius:NaN)",
        "Sphere(radius:2)",
        "Box(half_extents:(1,1,1))",
    ] {
        let scene = primitive_scene(
            PrimitiveShape::Sphere,
            &format!("Some((geometry:{geometry},sensor:false))"),
        );
        let err = prepare_game(&scene, "racer", Path::new("play.ron"))
            .err()
            .unwrap();
        assert!(err.to_string().contains("collider"));
    }
}
