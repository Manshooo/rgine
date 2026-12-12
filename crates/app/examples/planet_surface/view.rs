use super::*;
use engine_app::ecs::{Commands, Entity, World};
use engine_app::scene::{MeshKey, RelativeCamera, Renderable};

const SEA: [f32; 4] = [0.025, 0.115, 0.24, 1.];
const PALETTE: [[f32; 4]; 5] = [
    SEA,
    [0.04, 0.29, 0.38, 1.],
    [0.14, 0.48, 0.34, 1.],
    [0.45, 0.63, 0.34, 1.],
    [0.81, 0.87, 0.8, 1.],
];

struct Patch {
    detailed: bool,
    axis: DVec3,
    half_angle: f64,
    batches: Vec<(Entity, Renderable)>,
    cells: usize,
    triangles: usize,
}

// The palette belongs to the example. Keep patch membership and runtime
// addresses independent of material batches and camera visibility.
fn patches(
    grid: &Surface,
    detailed: bool,
    registry: &mut MeshRegistry,
    world: &mut World,
) -> Vec<Patch> {
    let mut groups = vec![vec![Vec::new(); PALETTE.len()]; 20];
    for id in grid.cells() {
        let p = grid.center(id).unwrap().normalize();
        let h = (p.x * 10. + p.y * 5.).sin()
            + (p.z * 14. - p.y * 8.).cos()
            + 0.4 * (p.x * 32. + p.z * 28.).sin();
        let band = if p.y.abs() > 0.86 {
            4
        } else {
            [-0.3, 0.1, 1.].partition_point(|&v| h > v)
        };
        groups[grid.patch(id).unwrap() as usize][band].push(id);
    }
    groups
        .into_iter()
        .map(|group| {
            let axis = group
                .iter()
                .flatten()
                .map(|&id| grid.center(id).unwrap())
                .sum::<DVec3>()
                .normalize();
            let mut min_dot = 1.0f64;
            let mut triangles = 0;
            let mut cells = 0;
            let mut batches = Vec::new();
            for (ids, color) in group.into_iter().zip(PALETTE) {
                if ids.is_empty() {
                    continue;
                }
                cells += ids.len();
                let mesh = Mesh::polygon_batch(ids.into_iter().map(|id| {
                    let center = grid.center(id).unwrap();
                    let ring = grid.corners(id).unwrap();
                    triangles += ring.len() - 2;
                    for p in &ring {
                        min_dot = min_dot.min(axis.dot(p.normalize()));
                    }
                    (
                        center.normalize().as_vec3(),
                        ring.into_iter().map(move |p| {
                            if detailed { center.lerp(p, 0.955) } else { p }.as_vec3()
                        }),
                    )
                }))
                .unwrap();
                batches.push((
                    world.spawn_empty(),
                    Renderable {
                        mesh: registry.insert(mesh),
                        color,
                    },
                ));
            }
            Patch {
                detailed,
                axis,
                half_angle: min_dot.acos(),
                batches,
                cells,
                triangles,
            }
        })
        .collect()
}

pub struct View {
    patches: [Vec<Patch>; 2],
    camera: Entity,
    core: Entity,
    sphere: MeshKey,
    pins: [Entity; 7],
}

impl View {
    pub fn new(planets: &[Planet; 2], meshes: &mut MeshRegistry, world: &mut World) -> Self {
        let camera = world.spawn_empty();
        world
            .insert(
                camera,
                Camera {
                    far: 1200.,
                    ..Camera::default()
                },
            )
            .unwrap();
        let sphere = meshes.insert(Mesh::sphere());
        let core = world.spawn_empty();
        world
            .insert(
                core,
                Renderable {
                    mesh: sphere,
                    color: [0.01, 0.03, 0.055, 1.],
                },
            )
            .unwrap();
        Self {
            patches: planets.each_ref().map(|p| {
                // Subpixel gaps shimmer at orbital scale. Use a closed,
                // disposable proxy there. Its addresses never leave this view.
                let proxy = Surface::generate(p.body, p.seed, 64, p.radius).unwrap();
                let mut batches = patches(&proxy, false, meshes, world);
                batches.extend(patches(&p.grid, true, meshes, world));
                batches
            }),
            camera,
            core,
            sphere,
            pins: std::array::from_fn(|_| world.spawn_empty()),
        }
    }

    pub fn draw(
        &self,
        commands: &mut Commands,
        demo: &Demo,
        snapshot: &FrameSnapshot,
        eye: Pose,
    ) -> (usize, usize) {
        let planet = &demo.planets[demo.active];
        let frame = planet.body.frame();
        let camera = RelativeCamera::new(snapshot, eye).unwrap();
        commands.insert(self.camera, camera.eye());
        let object = |position, size| {
            camera
                .object(
                    Pose {
                        frame,
                        position,
                        orientation: DQuat::IDENTITY,
                    },
                    Vec3::splat(size),
                )
                .unwrap()
        };
        commands.insert(self.core, object(DVec3::ZERO, planet.radius as f32 * 1.98));
        let local = snapshot.convert(eye, frame).unwrap().position;
        let horizon = (planet.radius / local.length()).acos();
        let mut counts = (0, 0);
        for (index, patches) in self.patches.iter().enumerate() {
            for patch in patches {
                let visible = index == demo.active
                    && patch.detailed == (local.length() - planet.radius < 45.)
                    && local.angle_between(patch.axis) <= horizon + patch.half_angle;
                if visible {
                    counts.0 += patch.cells;
                    counts.1 += patch.triangles;
                }
                for &(entity, renderable) in &patch.batches {
                    if visible {
                        commands.insert(entity, object(DVec3::ZERO, 1.));
                        commands.insert(entity, renderable);
                    } else {
                        commands.remove::<Renderable>(entity);
                    }
                }
            }
        }

        let mut pins = self.pins.into_iter();
        let mut pin = |id, diameter: f32, color| {
            let entity = pins.next().unwrap();
            let p = planet.grid.center(id).unwrap();
            commands.insert(entity, object(p, diameter));
            commands.insert(
                entity,
                Renderable {
                    mesh: self.sphere,
                    color,
                },
            );
        };
        let selected = demo.landing.region().unwrap_or(planet.seam);
        if demo.zoom < 1. {
            pin(
                selected,
                (local.length() - planet.radius) as f32 * 0.028,
                [1., 0.41, 0.06, 1.],
            );
        }
        if let Some(id) = demo.landing.highlight() {
            for cell in planet.preview(id) {
                pin(cell, 0.75, [0.28, 1., 0.55, 1.]);
            }
        }
        if let Some(cells) = planet.grid.footprint(planet.marker) {
            for &cell in cells {
                pin(cell, 0.88, [1., 0.48, 0.04, 1.]);
            }
        }
        for entity in pins {
            commands.remove::<Renderable>(entity);
        }
        counts
    }
}
