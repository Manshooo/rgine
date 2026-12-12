//! Run the first 3D scene with `cargo run --locked -p engine-app --example procedural_scene`.
//! Spheres from left to right: smooth dielectric, rough dielectric, smooth metal, rough metal.

use engine_app::App;
use engine_app::core::glam::{Mat4, Vec3};
use engine_app::ecs::{Component, World};
use engine_app::platform::{Input, KeyCode, PhysicalKey, WindowDesc};
use engine_app::scene::{
    Camera, DirectionalLight, HemisphereLight, Mesh, MeshRegistry, PbrMaterial, Renderable,
    SpecularEnvironment, Transform,
};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Component)]
struct OptionalBox;

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    engine_app::core::init_logging();
    let mut args = std::env::args_os().skip(1);
    let mode = args.next();
    let report_path = if mode
        .as_ref()
        .is_some_and(|arg| arg == "--render-v1-benchmark")
    {
        let path = args
            .next()
            .map_or_else(|| PathBuf::from("render-v1-benchmark.json"), PathBuf::from);
        if args.next().is_some() {
            return Err("usage: procedural_scene --render-v1-benchmark [report.json]".into());
        }
        Some(path)
    } else {
        None
    };
    let mut meshes = MeshRegistry::default();
    if mode.as_ref().is_some_and(|arg| arg == "--reflections") {
        let environment = SpecularEnvironment::from_radiance(64, |dir| {
            // Bright narrow studio panels make changes in reflection width visible.
            if dir.z > 0.0 && (dir.x.abs() - 0.32).abs() < 0.09 && dir.y.abs() < 0.65 {
                Vec3::new(4.0, 3.8, 3.6)
            } else if dir.y > 0.8 {
                Vec3::new(0.5, 0.7, 1.1)
            } else {
                Vec3::splat(0.025)
            }
        })?;
        meshes.set_specular_environment(Some(environment));
    }
    let cube = meshes.insert(Mesh::cube());
    let plane = meshes.insert(
        Mesh::plane()
            .with_checkerboard()
            .with_pbr_material(PbrMaterial::new(0.0, 0.82)),
    );
    let floor_color = Vec3::new(0.09, 0.17, 0.34);
    let mut app = App::new()
        .with_window(WindowDesc::new("rgine - procedural scene").with_size(960, 640))
        .with_skybox()
        .with_hemisphere_light(HemisphereLight::new(Vec3::splat(0.20), floor_color * 0.85).unwrap())
        .with_directional_light(DirectionalLight::new(Vec3::new(-1.0, 0.85, -0.25), 3.2).unwrap());
    let mut orbit = Orbit {
        yaw: 0.28,
        height: 0.48,
        radius: 6.2,
    };
    let world = app.world_mut();
    let camera = world.spawn_empty();
    world.insert(camera, Camera::default()).unwrap();
    world.insert(camera, orbit.transform()).unwrap();

    for (x, metallic, roughness) in [
        (-2.04, 0.0, 0.22),
        (-0.68, 0.0, 0.70),
        (0.68, 1.0, 0.22),
        (2.04, 1.0, 0.70),
    ] {
        let mesh =
            meshes.insert(Mesh::sphere().with_pbr_material(PbrMaterial::new(metallic, roughness)));
        let sphere = world.spawn_empty();
        world
            .insert(
                sphere,
                Transform {
                    translation: Vec3::new(x, 0.60, 0.0),
                    scale: Vec3::splat(1.20),
                    ..Transform::default()
                },
            )
            .unwrap();
        world
            .insert(
                sphere,
                Renderable {
                    mesh,
                    color: if metallic == 0.0 {
                        [0.66, 0.61, 0.52, 1.0]
                    } else {
                        [0.72, 0.39, 0.12, 1.0]
                    },
                },
            )
            .unwrap();
    }

    let floor = world.spawn_empty();
    world
        .insert(
            floor,
            Transform {
                scale: Vec3::splat(12.0),
                ..Transform::default()
            },
        )
        .unwrap();
    world
        .insert(
            floor,
            Renderable {
                mesh: plane,
                color: floor_color.extend(1.0).to_array(),
            },
        )
        .unwrap();

    let clear = [0.025, 0.035, 0.06, 1.0];
    if let Some(path) = report_path {
        let adapter = std::env::var("RGINE_BENCHMARK_ADAPTER")
            .unwrap_or_else(|_| "NVIDIA GeForce RTX 3060".into());
        let report = app.run_scene_benchmark(meshes, clear, adapter)?;
        let output = std::fs::File::create(&path)?;
        serde_json::to_writer_pretty(output, &report)?;
        println!(
            "Render v1 benchmark {}. Report written to {}.",
            if report.passed() {
                "passed"
            } else {
                "missed the frame delivery targets"
            },
            path.display()
        );
        return Ok(if report.passed() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        });
    }

    app.add_system(move |world, commands, step, _| {
        let mut orbit_changed = false;
        let mut toggle = false;
        for event in step.input() {
            let Input::Key {
                key: PhysicalKey::Code(key),
                pressed: true,
                repeat,
            } = event.input
            else {
                continue;
            };
            match key {
                KeyCode::ArrowLeft => orbit.yaw -= 0.09,
                KeyCode::ArrowRight => orbit.yaw += 0.09,
                KeyCode::ArrowUp => orbit.height = (orbit.height + 0.06).min(1.35),
                KeyCode::ArrowDown => orbit.height = (orbit.height - 0.06).max(0.08),
                KeyCode::KeyW => orbit.radius = (orbit.radius - 0.25).max(2.5),
                KeyCode::KeyS => orbit.radius = (orbit.radius + 0.25).min(15.0),
                KeyCode::Space if !repeat => {
                    toggle = !toggle;
                    continue;
                }
                _ => continue,
            }
            orbit_changed = true;
        }
        if orbit_changed {
            commands.insert(camera, orbit.transform());
        }
        if toggle {
            if let Some(entity) = optional_box(world) {
                commands.despawn(entity);
            } else {
                commands
                    .spawn_empty()
                    .insert(OptionalBox)
                    .insert(Transform {
                        translation: Vec3::new(1.8, 0.38, -0.9),
                        scale: Vec3::splat(0.76),
                        ..Transform::default()
                    })
                    .insert(Renderable {
                        mesh: cube,
                        color: [0.65, 0.56, 0.12, 1.0],
                    });
            }
        }
    });
    app.run_scene(meshes, clear)?;
    Ok(ExitCode::SUCCESS)
}

fn optional_box(world: &World) -> Option<engine_app::ecs::Entity> {
    let mut found = None;
    world
        .query::<&OptionalBox>()
        .for_each(|entity, _| found = Some(entity));
    found
}

struct Orbit {
    yaw: f32,
    height: f32,
    radius: f32,
}

impl Orbit {
    fn transform(&self) -> Transform {
        let target = Vec3::new(0.0, 0.6, 0.0);
        let horizontal = self.radius * self.height.cos();
        let position = target
            + Vec3::new(
                horizontal * self.yaw.sin(),
                self.radius * self.height.sin(),
                horizontal * self.yaw.cos(),
            );
        let (_, rotation, translation) = Mat4::look_at_rh(position, target, Vec3::Y)
            .inverse()
            .to_scale_rotation_translation();
        Transform {
            translation,
            rotation,
            ..Transform::default()
        }
    }
}
