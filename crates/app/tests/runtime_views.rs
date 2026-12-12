use engine_app::{
    App, GameTime, Simulation,
    core::glam::{DQuat, DVec3, Vec3},
    ecs::World,
    reference::{FrameError, FrameId, FrameSnapshot, Pose},
    runtime::{RuntimeId, RuntimeObjects},
    scene::{RelativeCamera, Transform},
};
use engine_scene::CompiledScene;
use std::time::Duration;

const ROOT: FrameId = FrameId::root(9);
const STEP: Duration = Duration::from_nanos(16_666_667);

fn pose(frame: FrameId, x: f64) -> Pose {
    Pose {
        frame,
        position: DVec3::X * x,
        orientation: DQuat::IDENTITY,
    }
}

#[test]
fn snapshots_reject_unknown_unrelated_duplicate_and_invalid_frames() {
    let time = GameTime::default();
    let frames = FrameSnapshot::new(time, ROOT.root, []).unwrap();
    let unknown = FrameId { local: 1, ..ROOT };
    let foreign = FrameId::root(10);
    let point = pose(ROOT, 1.0);
    assert_eq!(frames.convert(point, ROOT), Ok(point));
    assert_eq!(
        frames.convert(point, foreign),
        Err(FrameError::Unrelated(foreign))
    );
    assert_eq!(
        frames.convert(pose(foreign, 0.0), ROOT),
        Err(FrameError::Unrelated(foreign))
    );
    assert_eq!(
        frames.convert(pose(unknown, 2.0), unknown),
        Err(FrameError::Unknown(unknown))
    );
    assert_eq!(
        frames.convert(point, unknown),
        Err(FrameError::Unknown(unknown))
    );
    let invalid = Pose {
        orientation: DQuat::from_xyzw(0.0, 0.0, 0.0, 0.0),
        ..point
    };
    assert_eq!(
        frames.convert(invalid, ROOT),
        Err(FrameError::InvalidPose(ROOT))
    );
    let entry = (unknown, DVec3::X, DQuat::IDENTITY);
    assert_eq!(
        FrameSnapshot::new(time, ROOT.root, [entry, entry]).unwrap_err(),
        FrameError::Duplicate(unknown)
    );
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Record {
    pose: Pose,
    cell: Option<u32>,
}

type Objects = RuntimeObjects<Record>;

fn colonies() -> (Simulation, [RuntimeId; 2]) {
    let mut objects = Objects::new(ROOT.root);
    let bodies = [1e10, -1e10].map(|x| {
        objects.insert(Record {
            pose: pose(ROOT, x),
            cell: None,
        })
    });
    let scene: CompiledScene<u32> =
        ron::from_str("(schema_version:1,nodes:[(parent:None,data:42)])").unwrap();
    for body in bodies {
        // Instantiate the building once per colony. The loader's ECS world is disposable.
        scene
            .instantiate(|world, entity, &cell, _| {
                let building = objects.insert(Record {
                    pose: pose(body.frame(), 1000.0),
                    cell: Some(cell),
                });
                world.insert(entity, building).map(|_| ())
            })
            .unwrap();
    }
    let robot = objects.insert(Record {
        pose: pose(bodies[0].frame(), 1001.0),
        cell: None,
    });
    let mut app = App::new();
    app.insert_resource(objects);
    app.add_game_system(move |_, _, step, _| {
        let tick = step.game_time().tick;
        let objects = step.resources_mut().get_mut::<Objects>().unwrap();
        objects.get_mut(robot).unwrap().pose.position.z += 0.125;
        objects.get_mut(bodies[0]).unwrap().pose.orientation =
            DQuat::from_rotation_y(tick as f64 * 0.01);
    });
    (app.into_simulation(), bodies)
}

fn records(sim: &Simulation, body: RuntimeId) -> Vec<(RuntimeId, Record)> {
    sim.resources()
        .get::<Objects>()
        .unwrap()
        .iter()
        .filter(|(_, record)| record.pose.frame == body.frame())
        .map(|(id, record)| (id, *record))
        .collect()
}

fn rebuild(sim: &mut Simulation, body: RuntimeId) {
    let objects = sim.resources().get::<Objects>().unwrap();
    let frames = FrameSnapshot::new(
        sim.game_time(),
        ROOT.root,
        objects
            .iter()
            .filter(|(_, r)| r.pose.frame == ROOT)
            .map(|(id, r)| (id.frame(), r.pose.position, r.pose.orientation)),
    )
    .unwrap();
    let camera = RelativeCamera::new(&frames, pose(body.frame(), 1000.0)).unwrap();
    let mut view = World::new();
    for (id, record) in records(sim, body) {
        let entity = view.spawn_empty();
        view.insert(entity, id).unwrap();
        view.insert(entity, camera.object(record.pose, Vec3::ONE).unwrap())
            .unwrap();
    }
    *sim.world_mut() = view;
}

#[test]
fn unloading_a_view_keeps_compiled_and_generated_objects_at_the_headless_tick() {
    let (mut sim, [a, b]) = colonies();
    let (mut headless, bodies) = colonies();
    assert_eq!([a, b], bodies);
    let first = records(&sim, a)[0];
    let second = records(&sim, b)[0];
    assert_ne!(first.0, second.0);
    assert_ne!(first.1.pose.frame, second.1.pose.frame);
    assert_eq!(first.1.pose.position, second.1.pose.position);
    assert_eq!(first.1.cell, Some(42));
    for body in [a, b, a] {
        for sim in [&mut sim, &mut headless] {
            sim.advance(STEP * 5);
        }
        rebuild(&mut sim, body);
        assert_eq!(sim.game_time(), headless.game_time());
        let mut visible = Vec::new();
        sim.world()
            .query::<(&RuntimeId, &Transform)>()
            .for_each(|_, (&id, transform)| {
                let record = *sim.resources().get::<Objects>().unwrap().get(id).unwrap();
                assert_eq!(transform.translation.z, record.pose.position.z as f32);
                visible.push((id, record));
            });
        assert_eq!(visible, records(&headless, body));
    }
    assert_eq!(records(&sim, a)[1].1.pose.position.z, 15.0 * 0.125);
}

#[test]
fn removing_the_object_retires_its_id_even_when_the_view_slot_is_reused() {
    let mut store = RuntimeObjects::new(ROOT.root);
    let mut world = World::new();
    let old = store.insert(pose(ROOT, 0.0));
    let entity = world.spawn_empty();
    world.insert(entity, old).unwrap();
    let record = store.remove(old).unwrap();
    assert!(world.despawn(entity));
    let new = store.insert(record);
    let replacement = world.spawn_empty();
    world.insert(replacement, new).unwrap();
    assert_eq!(entity.index(), replacement.index());
    assert_ne!(old, new);
    assert_eq!(store.get(old), None);
    assert_eq!(store.get(new), Some(&record));
}
