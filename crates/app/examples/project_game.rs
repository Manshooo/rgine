//! Native Play host for the editor's racing and tile-puzzle project fixtures.
use engine_app::{
    App,
    core::glam::{EulerRot, Quat, Vec3},
    ecs::{Component, World},
    platform::{Input, KeyCode, PhysicalKey, WindowDesc},
    scene::{Camera, Mesh, MeshRegistry, Renderable, Transform},
};
use engine_scene::{
    CompiledScene,
    project::{ProjectNode, ProjectValue},
};

#[derive(Component)]
enum Control {
    Drive(f32),
    Turn(f32),
}

fn advance(world: &World) {
    world
        .query::<(&Control, &mut Transform)>()
        .for_each(|_, (control, transform)| match control {
            Control::Drive(stride) => {
                transform.translation.x =
                    (transform.translation.x + stride + 3.0).rem_euclid(6.0) - 3.0
            }
            Control::Turn(angle) => transform.rotation *= Quat::from_rotation_z(angle.to_radians()),
        });
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [mode, path] = args.as_slice() else {
        return Err("expected racer|puzzle and snapshot".into());
    };
    let (component, field, title) = match mode.to_str() {
        Some("racer") => ("Vehicle", "stride", "Sprint track - Space to drive"),
        Some("puzzle") => ("Tile", "degrees", "Turn puzzle - Space to rotate"),
        _ => return Err("unknown game configuration".into()),
    };
    let scene: CompiledScene<ProjectNode> = ron::from_str(&std::fs::read_to_string(path)?)?;
    let mut meshes = MeshRegistry::default();
    let cube = meshes.insert(Mesh::cube());
    let mut world = scene
        .instantiate(|world, entity, node, _| {
            let [x, y, z] = node.rotation.unwrap_or_default().map(f32::to_radians);
            world
                .insert(
                    entity,
                    Transform {
                        translation: node.position.unwrap_or_default().into(),
                        rotation: Quat::from_euler(EulerRot::XYZ, x, y, z),
                        scale: node.scale.unwrap_or([1.0; 3]).into(),
                    },
                )
                .map_err(|_| "missing scene entity")?;
            world
                .insert(
                    entity,
                    Renderable {
                        mesh: cube,
                        color: [0.3, 0.7, 0.9, 1.0],
                    },
                )
                .map_err(|_| "missing render entity")?;
            if let Some(fields) = node.components.get(component) {
                let Some(ProjectValue::Number(value)) = fields.get(field) else {
                    return Err("missing numeric game property");
                };
                let control = if component == "Vehicle" {
                    Control::Drive(*value as f32)
                } else {
                    Control::Turn(*value as f32)
                };
                world
                    .insert(entity, control)
                    .map_err(|_| "missing game entity")?;
            }
            Ok(())
        })
        .map_err(|error| error.to_string())?;
    let camera = world.spawn_empty();
    world.insert(camera, Camera::default()).unwrap();
    world
        .insert(
            camera,
            Transform {
                translation: Vec3::new(0.0, 0.0, 7.0),
                ..Default::default()
            },
        )
        .unwrap();
    let mut app = App::new().with_window(WindowDesc::new(title)).with_skybox();
    *app.world_mut() = world;
    app.add_system(|world, _, step, _| {
        for event in step.input() {
            if matches!(
                event.input,
                Input::Key {
                    key: PhysicalKey::Code(KeyCode::Space),
                    pressed: true,
                    repeat: false,
                    ..
                }
            ) {
                advance(world);
            }
        }
    });
    app.run_scene(meshes, [0.04, 0.06, 0.08, 1.0])?;
    Ok(())
}
