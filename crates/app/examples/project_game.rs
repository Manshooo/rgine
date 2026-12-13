//! Native Play host for the editor's racing and tile-puzzle project fixtures.
use engine_app::{
    ActionBinding, ActionEvent, App, InputActions, InputContext,
    core::glam::{EulerRot, Mat4, Quat, Vec3, Vec4},
    ecs::{Component, World},
    platform::{KeyCode, PhysicalKey, WindowDesc},
    scene::{
        Camera, DirectionalLight, Mesh, MeshRegistry, NodeMatrix, PbrMaterial, Renderable,
        Transform,
    },
};
use engine_physics::{
    BodyKind, Collider, PhysicsPose, PhysicsWorld, RigidBody, primitive_collider,
};
use engine_scene::{
    CompiledScene,
    project::{Body, PlayNode, ProjectValue},
};
use std::path::Path;
#[path = "project_game/overlay.rs"]
mod overlay;

#[cfg(test)]
#[path = "project_game/tests.rs"]
mod tests;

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
    let (mode, path, profile) = match args.as_slice() {
        [mode, path] => (mode, path, false),
        [mode, flag, path] if flag == "--profile" => (mode, path, true),
        _ => return Err("expected racer|puzzle [--profile] and snapshot".into()),
    };
    let path = Path::new(path);
    let scene: CompiledScene<PlayNode> = ron::from_str(&std::fs::read_to_string(path)?)?;
    let (app, meshes) = prepare_game(&scene, mode.to_str().ok_or("Invalid mode")?, path)?;
    let clear = [0.04, 0.06, 0.08, 1.0];
    if profile {
        let mut clock = App::new().into_simulation();
        clock.start_recording();
        for _ in 0..120 {
            clock.advance(std::time::Duration::from_nanos(16_666_667));
        }
        let report = app.run_scene_replay(
            meshes,
            clear,
            clock.finish_recording().unwrap(),
            0,
            engine_app::capture::CaptureLimit::new(240),
        )?;
        let capture = report.capture.ok_or("Frame capture unavailable")?;
        std::fs::create_dir_all(".rgine")?;
        let mut report = tempfile::NamedTempFile::new_in(".rgine")?;
        serde_json::to_writer(report.as_file_mut(), &capture)?;
        report.persist(".rgine/profile.json")?;
        println!("Captured 120 frames in .rgine/profile.json");
    } else {
        app.run_scene(meshes, clear)?;
    }
    Ok(())
}

fn prepare_game(
    scene: &CompiledScene<PlayNode>,
    mode: &str,
    path: &Path,
) -> Result<(App, MeshRegistry), Box<dyn std::error::Error>> {
    let (component, field, title) = match mode {
        "racer" => ("Vehicle", "stride", "Sprint track"),
        "puzzle" => ("Tile", "degrees", "Turn puzzle"),
        _ => return Err("unknown game configuration".into()),
    };
    let mut meshes = MeshRegistry::default();
    let cube = meshes.insert(Mesh::cube());
    let mut camera_assigned = false;
    let mut light = None;
    let mut binding = None;
    let mut panels = Vec::new();
    let mut world = scene
        .instantiate(|world, entity, node, _| {
            let settings = &node.systems;
            if let Some(panel) = overlay::Panel::from_node(node).map_err(|e| e.to_string())? {
                panels.push(panel);
            }
            if let Some(key) = &settings.input {
                if binding.is_some() {
                    return Err("Assign only one Advance key in the scene".into());
                }
                binding = Some(ron::from_str::<KeyCode>(key).map_err(|e| e.to_string())?);
            }
            if let Some(clip) = &settings.audio {
                println!("Audio on {}: {}", node.id, clip.display());
            }
            let [x, y, z] = node.rotation.unwrap_or_default().map(f32::to_radians);
            let mut pose = PhysicsPose {
                translation: node.position.unwrap_or_default().into(),
                rotation: Quat::from_euler(EulerRot::XYZ, x, y, z),
            };
            if !pose.translation.is_finite() || !pose.rotation.is_normalized() {
                return Err("Invalid node transform".into());
            }
            let mut collider = settings.collider.as_ref().map(Into::into);
            if let Some(p) = &node.primitive {
                if node.mesh.is_some() || collider.is_some() {
                    return Err("Primitive conflicts with mesh or legacy box collider".into());
                }
                let mut matrix = Mat4::from_cols_array_2d(&p.world);
                if !matrix.is_finite()
                    || matrix.row(3) != Vec4::W
                    || !p.tint.iter().all(|v| (0.0..=1.0).contains(v))
                {
                    return Err("Invalid primitive world matrix or tint".into());
                }
                pose.translation = matrix.w_axis.truncate();
                pose.rotation = Quat::IDENTITY;
                if let Some(data) = p.collider {
                    let (expected, rigid) = primitive_collider(p.shape, matrix, data.sensor)?;
                    if data != expected {
                        return Err("Primitive collider dimensions disagree with its mesh".into());
                    }
                    collider = Some(data);
                    pose = rigid;
                }
                // Keep the residual linear map, including mirrored or sheared visuals.
                matrix.w_axis = Vec4::W;
                let residual = Mat4::from_quat(pose.rotation.conjugate()) * matrix;
                world.insert(entity, NodeMatrix(residual)).unwrap();
                world
                    .insert(
                        entity,
                        Renderable {
                            mesh: meshes.primitive(p.shape),
                            color: p.tint,
                        },
                    )
                    .unwrap();
            }
            let offset = if settings.body.is_some() {
                PhysicsPose::default()
            } else {
                pose
            };
            let collider = collider
                .map(|data| Collider::from_project(data, offset))
                .transpose()?;
            if let Some(body) = &settings.body {
                let kind = match body {
                    Body::Dynamic => BodyKind::Dynamic,
                    Body::Fixed => BodyKind::Fixed,
                    Body::Kinematic => BodyKind::Kinematic,
                };
                world.insert(entity, RigidBody::new(kind, pose)).unwrap();
            }
            if let Some(collider) = collider {
                world.insert(entity, collider).unwrap();
            }
            world
                .insert(
                    entity,
                    Transform {
                        translation: pose.translation,
                        rotation: pose.rotation,
                        scale: if node.primitive.is_some() {
                            Vec3::ONE
                        } else {
                            node.scale.unwrap_or([1.0; 3]).into()
                        },
                    },
                )
                .map_err(|_| "missing scene entity")?;
            if let Some(c) = &settings.camera {
                if camera_assigned {
                    return Err("Assign only one game camera".into());
                }
                camera_assigned = true;
                world
                    .insert(
                        entity,
                        Camera {
                            vertical_fov: c.fov_degrees.to_radians(),
                            near: c.near,
                            far: c.far,
                        },
                    )
                    .unwrap();
            }
            if let Some(l) = &settings.light {
                if light.is_some() {
                    return Err("Assign only one directional light".into());
                }
                light = Some(
                    DirectionalLight::new(l.direction.into(), l.intensity)
                        .ok_or("Invalid light")?,
                );
            }
            if node.primitive.is_none()
                && (settings.camera.is_none() && settings.light.is_none()
                    || settings.material.is_some())
            {
                let (mesh, color) = if let Some(m) = &settings.material {
                    let [r, g, b] = m.color;
                    (
                        meshes.insert(
                            Mesh::cube()
                                .with_pbr_material(PbrMaterial::new(m.metallic, m.roughness)),
                        ),
                        [r, g, b, 1.0],
                    )
                } else {
                    (cube, [0.3, 0.7, 0.9, 1.0])
                };
                world
                    .insert(entity, Renderable { mesh, color })
                    .map_err(|_| "missing render entity")?;
            }
            if let Some(fields) = node.components.get(component) {
                let Some(ProjectValue::Number(value)) = fields.get(field) else {
                    return Err("missing numeric game property".to_owned());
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
    if !camera_assigned {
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
    }
    let key = binding.unwrap_or(KeyCode::Space);
    let mut app = App::new()
        .with_window(WindowDesc::new(format!("{title} · {key:?}")))
        .with_skybox();
    if let Some(light) = light {
        app = app.with_directional_light(light);
    }
    app = overlay::install(app, panels, path.with_file_name("reload.ron"))?;
    let mut physics = PhysicsWorld::install(&mut world, Vec3::new(0.0, -9.81, 0.0));
    *app.world_mut() = world;
    let mut actions = InputActions::default();
    actions
        .push_context(InputContext::default().bind(ActionBinding::Key(PhysicalKey::Code(key)), ()));
    app.set_input_actions(actions, |_, _, _| false);
    app.add_system(move |world, commands, step, _| {
        for event in step.actions::<()>().unwrap().events() {
            if matches!(event, ActionEvent::Pressed(())) {
                advance(world);
            }
        }
        physics.step(world, commands, step.delta());
        for contact in physics.contacts() {
            println!(
                "Contact {:?} · {}",
                contact.entities,
                if contact.started { "started" } else { "ended" }
            );
        }
        world
            .query::<(&PhysicsPose, &mut Transform)>()
            .for_each(|_, (pose, t)| {
                t.translation = pose.translation;
                t.rotation = pose.rotation;
            });
    });
    println!("Game ready · Advance = {key:?}");
    Ok((app, meshes))
}
