#![cfg(feature = "authoring")]

use engine_core::TypeRegistry;
use engine_scene::{
    ObjectId, PrefabInstance, PrimitiveNode, PrimitiveShape, PrimitiveSpawn, Truth,
    lower_primitive, register_prefabs, register_primitives,
};
use uuid::Uuid;

const ID: ObjectId = ObjectId::from_u128(1);

fn registry() -> TypeRegistry {
    let mut registry = TypeRegistry::default();
    register_primitives(&mut registry);
    register_prefabs(&mut registry);
    registry
}

#[test]
fn defaults_native_shapes_and_extreme_finite_poses() {
    let registry = registry();
    let mut scene = Truth::new(&registry);
    scene.create::<PrimitiveNode>(ID, None).unwrap();
    let lower = |scene: &Truth<'_>| lower_primitive(ID, scene.object(ID).unwrap()).unwrap();
    assert_eq!(
        lower(&scene),
        PrimitiveSpawn {
            shape: PrimitiveShape::Cube,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            tint: [1.0; 4],
        }
    );
    for (name, shape) in [
        ("cube", PrimitiveShape::Cube),
        ("cylinder", PrimitiveShape::Cylinder),
        ("plane", PrimitiveShape::Plane),
        ("sphere", PrimitiveShape::Sphere),
    ] {
        scene.set_property(ID, "shape", &name.to_owned()).unwrap();
        assert_eq!(lower(&scene).shape, shape);
    }
    scene
        .set_property(ID, "scale", &[-1.0_f32, 0.0, 1.0])
        .unwrap();
    for w in [f32::MAX, f32::MIN_POSITIVE] {
        scene
            .set_property(ID, "rotation", &[0.0, 0.0, 0.0, w])
            .unwrap();
        assert_eq!(lower(&scene).rotation, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(lower(&scene).scale, [-1.0, 0.0, 1.0]);
    }
}

#[test]
fn invalid_fields_identify_the_resolved_node_and_property() {
    let registry = registry();
    for (field, value, reason) in [
        ("shape", r#""Cube""#, "unknown shape"),
        ("translation", "(1.0,2.0)", "could not read"),
        ("rotation", "(0,0,0,0)", "nonzero"),
        ("scale", "(1.0,inf,1.0)", "finite"),
    ] {
        let text = format!(
            r#"(schema_version:2,objects:{{"{ID}":(
            object_type:(name:"rgine.primitive",version:1),parent:None,
            properties:{{"{field}":{value}}}
        )}})"#
        );
        let scene = Truth::from_ron(&registry, &text).unwrap();
        let error = lower_primitive(ID, scene.object(ID).unwrap()).unwrap_err();
        assert_eq!((error.object, error.field), (ID, field));
        assert!(error.reason.contains(reason), "{error}");
    }
}

#[test]
fn tint_is_validated_after_applying_placement_overrides() {
    let registry = registry();
    let [child, instance] = [2, 10].map(ObjectId::from_u128);
    let mut prefab = Truth::new(&registry);
    prefab.create::<PrimitiveNode>(ID, None).unwrap();
    prefab.create::<PrimitiveNode>(child, Some(ID)).unwrap();
    prefab.set_property(child, "tint", &[2.0_f32; 4]).unwrap();
    for tint in [[1.0_f32; 4], [-0.1; 4]] {
        let mut link = PrefabInstance::new(Uuid::from_u128(100), ID);
        let resolved = link.node_id(instance, child);
        link.set_override(&prefab, child, "tint", &tint).unwrap();
        let mut scene = Truth::new(&registry);
        scene.create_prefab(instance, None, link).unwrap();
        let snapshot = scene.resolve_prefabs(|_| Some(&prefab)).unwrap();
        let result = lower_primitive(resolved, snapshot.object(resolved).unwrap());
        if tint[0] == 1.0 {
            assert_eq!(result.unwrap().tint, tint);
        } else {
            let error = result.unwrap_err();
            assert_eq!((error.object, error.field), (resolved, "tint"));
            assert!(error.reason.contains("[0, 1]"));
        }
    }
}
