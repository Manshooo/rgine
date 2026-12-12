use engine_app::{
    GameTime,
    core::glam::{DQuat, DVec3, Vec3},
    ecs::{Entity, World},
    reference::{FrameSnapshot, Pose},
    runtime::RuntimeId,
    scene::{Camera, Mesh, MeshKey, MeshRegistry, RelativeCamera, Renderable, Transform},
    surface::{CellId, Surface},
};

use crate::colony::{Colony, Kind, RADIUS};

pub fn frames(now: GameTime, bodies: [RuntimeId; 2]) -> FrameSnapshot {
    let t = now.elapsed.as_secs_f64();
    FrameSnapshot::new(
        now,
        bodies[0].frame().root,
        bodies.into_iter().enumerate().map(|(i, id)| {
            let phase = i as f64 * 2. + t * 0.1;
            (
                id.frame(),
                DVec3::new(phase.cos(), 0., phase.sin()) * 1e9,
                DQuat::from_rotation_y(t * 0.2),
            )
        }),
    )
    .unwrap()
}

pub fn pose(body: RuntimeId, position: DVec3) -> Pose {
    Pose {
        frame: body.frame(),
        position,
        orientation: DQuat::IDENTITY,
    }
}

pub fn camera(body: RuntimeId, distance: f64) -> Pose {
    pose(body, DVec3::Z * distance)
}

fn entity(world: &mut World) -> Entity {
    let id = world.spawn_empty();
    world.insert(id, Transform::default()).unwrap();
    id
}

fn object(world: &mut World, mesh: MeshKey, color: [f32; 4]) -> Entity {
    let id = entity(world);
    world.insert(id, Renderable { mesh, color }).unwrap();
    id
}

pub struct View {
    eye: Entity,
    planet: Entity,
    buildings: Vec<Entity>,
    workers: Vec<Entity>,
    pub marker: Entity,
}

impl View {
    pub fn new(
        world: &mut World,
        meshes: &mut MeshRegistry,
        buildings: usize,
        workers: usize,
    ) -> Self {
        let eye = entity(world);
        world.insert(eye, Camera::default()).unwrap();
        let cube = meshes.insert(Mesh::cube());
        let sphere = meshes.insert(Mesh::sphere());
        Self {
            eye,
            planet: object(world, sphere, [1.; 4]),
            buildings: (0..buildings)
                .map(|_| object(world, cube, [0.94, 0.56, 0.18, 1.]))
                .collect(),
            workers: (0..workers)
                .map(|_| object(world, sphere, [0.95, 0.98, 1., 1.]))
                .collect(),
            marker: object(world, cube, [0., 1., 0.8, 1.]),
        }
    }

    pub fn show(
        &self,
        world: &World,
        camera: &RelativeCamera,
        id: RuntimeId,
        colony: &Colony,
        surface: &Surface,
        marker: Option<CellId>,
    ) {
        let mut transforms = world.query::<&mut Transform>();
        *transforms.get_mut(self.eye).unwrap() = camera.eye();
        *transforms.get_mut(self.planet).unwrap() = camera
            .object(pose(id, DVec3::ZERO), Vec3::splat(2. * RADIUS as f32))
            .unwrap();
        world
            .query::<&mut Renderable>()
            .get_mut(self.planet)
            .unwrap()
            .color = match colony.kind {
            Kind::Temperate => [0.045, 0.28, 0.21, 1.],
            Kind::Rock => [0.42, 0.16, 0.1, 1.],
            Kind::Ice => [0.13, 0.37, 0.64, 1.],
        };
        let mut place = |e, point: Option<DVec3>, scale: f32| {
            *transforms.get_mut(e).unwrap() = point.map_or_else(hidden, |p| {
                camera
                    .object(
                        pose(id, p + p.normalize() * scale as f64 * 0.5),
                        Vec3::splat(scale),
                    )
                    .unwrap()
            });
        };
        for (i, &e) in self.buildings.iter().enumerate() {
            place(
                e,
                colony.buildings.get(i).and_then(|b| {
                    surface.center(CellId {
                        body: id,
                        index: b.cells[0],
                    })
                }),
                0.48,
            );
        }
        for (i, &e) in self.workers.iter().enumerate() {
            place(
                e,
                colony.workers.get(i).map(|w| w.position(id, surface)),
                0.24,
            );
        }
        place(self.marker, marker.and_then(|c| surface.center(c)), 0.32);
    }
}

pub fn hidden() -> Transform {
    Transform {
        translation: Vec3::Z * 200.,
        ..Default::default()
    }
}
