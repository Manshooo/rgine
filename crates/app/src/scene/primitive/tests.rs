use engine_core::glam::{Mat4, Quat, Vec3};
use engine_ecs::{ChildOf, Component};
use engine_render::scene::BuiltinMesh;
use engine_scene::{CompiledScene, PrimitiveShape::*};
use serde::{Deserialize, Serialize};

use super::*;
use crate::scene::{extract, publish_transforms};

#[derive(Serialize, Deserialize)]
enum Spawn {
    Root([f32; 3]),
    Primitive(PrimitiveSpawn),
    Marker(u32),
}

#[derive(Component, Debug)]
struct Marker(u32);

fn cooked() -> CompiledScene<Spawn> {
    ron::from_str(include_str!("greybox.ron")).unwrap()
}

// Also run with just engine-app/primitives, without a Truth reader in the binary.
#[test]
fn cooked_placements_extract_shared_geometry_and_game_markers() {
    let mut meshes = MeshRegistry::default();
    let mut world = cooked()
        .instantiate(|world, entity, spawn, _| {
            match spawn {
                Spawn::Root(offset) => {
                    world
                        .insert(
                            entity,
                            LocalTransform {
                                translation: (*offset).into(),
                                ..Default::default()
                            },
                        )
                        .unwrap();
                }
                Spawn::Primitive(data) => {
                    assert!(install_primitive(world, entity, &mut meshes, data));
                    assert!(world.get::<engine_physics::Collider>(entity).is_none());
                    assert!(world.get::<engine_physics::RigidBody>(entity).is_none());
                }
                Spawn::Marker(id) => {
                    world.insert(entity, Marker(*id)).unwrap();
                }
            }
            Ok::<_, ()>(())
        })
        .unwrap();
    publish_transforms(&mut world);
    let scene = extract(&world);
    assert_eq!(scene.objects.len(), 2);
    let key = meshes.builtin(BuiltinMesh::Cylinder);
    let mut roots = Vec::new();
    world.query::<&Marker>().for_each(|entity, marker| {
        assert_eq!(marker.0, 42);
        let root = world.relation_targets::<ChildOf>(entity).next().unwrap();
        roots.push(world.get::<LocalTransform>(root).unwrap().translation.x);
    });
    roots.sort_by(f32::total_cmp);
    assert_eq!(roots, [-3.0, 3.0]);
    for (x, color) in [(-3.0, [1.0, 0.25, 0.0, 1.0]), (3.0, [0.0, 0.5, 1.0, 0.25])] {
        let draw = scene
            .objects
            .iter()
            .find(|draw| draw.color == color)
            .unwrap();
        assert_eq!(draw.mesh, key);
        assert_eq!(
            draw.transform,
            Mat4::from_scale_rotation_translation(
                Vec3::new(1.0, 2.0, 1.0),
                Quat::from_xyzw(0.0, 0.0, 1.0, 0.0),
                Vec3::new(x, 2.0, 0.0)
            )
        );
    }
}

#[test]
fn native_shapes_are_cached_only_in_their_own_registry() {
    let mut first = MeshRegistry::default();
    let mut second = MeshRegistry::default();
    let mut keys = std::collections::HashSet::new();
    for (shape, builtin) in [
        (Cube, BuiltinMesh::Cube),
        (Plane, BuiltinMesh::Plane),
        (Cylinder, BuiltinMesh::Cylinder),
        (Sphere, BuiltinMesh::Sphere),
    ] {
        let data = PrimitiveSpawn {
            shape,
            translation: [0.0; 3],
            scale: [1.0; 3],
            rotation: Quat::IDENTITY.to_array(),
            tint: [1.0; 4],
        };
        let (pose, draw) = primitive_components(&mut first, &data);
        assert_eq!(pose, LocalTransform::default());
        assert_eq!(draw.mesh, first.builtin(builtin));
        assert!(keys.insert(draw.mesh));
        assert_ne!(draw.mesh, primitive_components(&mut second, &data).1.mesh);
    }
}

#[cfg(feature = "hot-reload")]
#[test]
fn cooking_a_mixed_prefab_reproduces_the_runtime_fixture() {
    use engine_asset::{AssetGuid, SourceFiles};
    use engine_core::{Reflect, TypeRegistry};
    use engine_scene::{
        ObjectId, PrefabInstance, PrimitiveNode, SceneTypeName, Truth, lower_primitive,
        register_prefabs, register_primitives,
    };

    #[derive(Reflect)]
    #[allow(dead_code)]
    struct Anchor {
        offset: [f32; 3],
    }
    #[derive(Reflect)]
    #[allow(dead_code)]
    struct SpawnPoint {
        code: u32,
    }

    let mut registry = TypeRegistry::default();
    register_prefabs(&mut registry);
    let primitive = register_primitives(&mut registry);
    registry
        .register_reflect::<Anchor>()
        .insert_metadata(SceneTypeName("game.anchor"));
    registry
        .register_reflect::<SpawnPoint>()
        .insert_metadata(SceneTypeName("game.spawn"));
    let [root, mesh, marker, left, right] = [1, 2, 3, 10, 11].map(ObjectId::from_u128);
    let mut prefab = Truth::new(&registry);
    prefab.create::<Anchor>(root, None).unwrap();
    prefab.create::<PrimitiveNode>(mesh, Some(root)).unwrap();
    prefab.create::<SpawnPoint>(marker, Some(root)).unwrap();
    prefab.set_property(marker, "code", &42_u32).unwrap();
    prefab
        .set_property(mesh, "shape", &String::from("cylinder"))
        .unwrap();
    prefab
        .set_property(mesh, "translation", &[0.0_f32, 2.0, 0.0])
        .unwrap();
    prefab
        .set_property(mesh, "rotation", &[0.0_f32, 0.0, 2.0, 0.0])
        .unwrap();
    prefab
        .set_property(mesh, "scale", &[1.0_f32, 2.0, 1.0])
        .unwrap();
    prefab
        .set_property(mesh, "tint", &[1.0_f32, 0.25, 0.0, 1.0])
        .unwrap();
    let mut scene = Truth::new(&registry);
    for (instance, x) in [(left, -3.0_f32), (right, 3.0)] {
        let mut link = PrefabInstance::new(AssetGuid::from_u128(100), root);
        link.set_override(&prefab, root, "offset", &[x, 0.0, 0.0])
            .unwrap();
        if instance == right {
            link.set_override(&prefab, mesh, "tint", &[0.0_f32, 0.5, 1.0, 0.25])
                .unwrap();
        }
        scene.create_prefab(instance, None, link).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let level = dir.path().join("level.ron");
    let source = dir.path().join("anchor.ron");
    std::fs::write(&level, scene.to_ron().unwrap()).unwrap();
    std::fs::write(&source, prefab.to_ron().unwrap()).unwrap();
    let resolved =
        engine_scene::load_scene(&registry, level, &mut SourceFiles::default(), |guid, _| {
            Ok((guid == AssetGuid::from_u128(100)).then(|| source.clone()))
        })
        .unwrap();
    let artifact = resolved
        .truth()
        .compile(|id, node, _| {
            Ok::<_, engine_scene::PrimitiveError>(if node.type_key() == primitive {
                Spawn::Primitive(lower_primitive(id, node)?)
            } else if let Some(offset) = node.property("offset") {
                Spawn::Root(offset.read().unwrap())
            } else {
                Spawn::Marker(node.property("code").unwrap().read().unwrap())
            })
        })
        .unwrap()
        .into_compiled();
    assert_eq!(
        ron::to_string(&artifact).unwrap(),
        ron::to_string(&cooked()).unwrap()
    );
}
