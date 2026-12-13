use super::*;
use crate::{
    document::{Document, registry},
    hierarchy::{Action, Hierarchy, Panel},
    preview::Preview,
    systems::Section,
    view::Actions,
};
use engine_scene::{
    CompiledScene,
    PrimitiveShape::*,
    project::{ColliderGeometry, PlayNode},
};

#[test]
fn editor_creation_round_trips_selection_visuals_colliders_and_history() {
    let reg = registry();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("level.scene.ron");
    let path = Some(dir.path().join("profile/colliders.ron"));
    let mut ui = Hierarchy::new(Document::new(&reg));
    ui.preferences = Preferences::at(path.clone());
    assert!(!ui.preferences.colliders);
    ui.act(Action::Add).unwrap();
    let parent = ui.document.selected.unwrap();
    for (field, value) in [
        ("position", "(7,8,9)"),
        ("rotation", "(0,90,0)"),
        ("scale", "(2,2,2)"),
    ] {
        ui.document.edit_field(parent, field, value).unwrap();
    }
    let mut expected = Vec::new();
    for enabled in [false, true] {
        assert_eq!(ui.preferences.colliders, enabled);
        for shape in [Cube, Plane, Cylinder, Sphere] {
            ui.act(Action::Select(Some(parent))).unwrap();
            ui.act(Action::Section(Section::Primitives)).unwrap();
            let action = Action::CreatePrimitive(shape);
            assert!(
                Actions::panel_rows(&ui, Panel::Section(Section::Primitives))
                    .iter()
                    .any(|(_, a)| *a == Some(action))
            );
            let before = ui.document.truth().journal().len();
            ui.act(action).unwrap();
            let id = ui.document.selected.unwrap();
            assert_eq!(ui.document.truth().journal().len(), before + 1);
            assert_eq!(
                ui.document.truth().object(id).unwrap().parent(),
                Some(parent)
            );
            let created = ui.document.truth().to_ron().unwrap();
            ui.act(Action::Undo).unwrap();
            assert!(ui.document.truth().object(id).is_none());
            ui.act(Action::Redo).unwrap();
            assert_eq!(ui.document.truth().to_ron().unwrap(), created);
            for (field, value) in [
                ("translation", "(1,2,3)"),
                ("rotation", "(0,0,1,0)"),
                ("scale", "(3,3,3)"),
                ("tint", "(0.3,0.6,0.9,1)"),
            ] {
                ui.document.edit_field(id, field, value).unwrap();
            }
            if enabled && shape == Sphere {
                ui.document
                    .edit_field(id, "collider_sensor", "true")
                    .unwrap();
            }
            expected.push((id, shape, enabled));
        }
        let before = ui.document.truth().to_ron().unwrap();
        let revision = ui.document.revision();
        ui.act(Action::ToggleColliders).unwrap();
        assert_eq!(ui.document.revision(), revision);
        assert_eq!(ui.document.truth().to_ron().unwrap(), before);
        assert_eq!(Preferences::at(path.clone()).colliders, !enabled);
    }
    ui.document.save(&file).unwrap();
    let mut doc = Document::new(&reg);
    doc.open(&file).unwrap();
    doc.selected = None;
    let mut preview = Preview::new();
    assert_eq!(preview.update(&doc, Some([0, 0, 800, 600])), None);
    assert_eq!(preview.scene.objects.len(), 9);
    let matrix = Mat4::from_scale_rotation_translation(
        Vec3::splat(6.),
        Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) * Quat::from_xyzw(0., 0., 1., 0.),
        Vec3::new(13., 12., 7.),
    );
    for &(id, shape, _) in &expected {
        let node = doc.truth().object(id).unwrap();
        assert_eq!(node.parent(), Some(parent));
        let local = lower(id, node).unwrap();
        assert_eq!(local.translation, [1., 2., 3.]);
        assert_eq!(local.rotation, [0., 0., 1., 0.]);
        assert_eq!(local.scale, [3.; 3]);
        assert_eq!(local.tint, [0.3, 0.6, 0.9, 1.]);
        let key = preview.meshes.primitive(shape);
        assert_eq!(
            preview
                .scene
                .objects
                .iter()
                .filter(|o| o.mesh == key
                    && o.color == local.tint
                    && o.transform.abs_diff_eq(matrix, 1e-5))
                .count(),
            2
        );
    }
    let scene: CompiledScene<PlayNode> = ron::from_str(&doc.snapshot().unwrap()).unwrap();
    scene
        .instantiate(|_, _, node, _| {
            if node.id == parent.to_string() {
                assert!(node.primitive.is_none());
            } else {
                let i = expected
                    .iter()
                    .position(|(id, _, _)| id.to_string() == node.id)
                    .unwrap();
                let (_, shape, enabled) = expected.remove(i);
                let p = node.primitive.as_ref().unwrap();
                assert_eq!(p.shape, shape);
                assert_eq!(p.tint, [0.3, 0.6, 0.9, 1.]);
                assert!(Mat4::from_cols_array_2d(&p.world).abs_diff_eq(matrix, 1e-5));
                assert_eq!(p.collider.is_some(), enabled);
                if let Some(c) = p.collider {
                    assert_eq!(c.sensor, shape == Sphere);
                    match (shape, c.geometry) {
                        (Cube | Plane, ColliderGeometry::Box { half_extents }) => {
                            let y = if shape == Cube { 3. } else { 0.005 };
                            assert!(
                                Vec3::from(half_extents).abs_diff_eq(Vec3::new(3., y, 3.), 1e-5)
                            );
                        }
                        (Sphere, ColliderGeometry::Sphere { radius }) => {
                            assert!((radius - 3.).abs() < 1e-5)
                        }
                        (
                            Cylinder,
                            ColliderGeometry::CylinderY {
                                half_height,
                                radius,
                            },
                        ) => assert!((radius - 3.).abs() < 1e-5 && (half_height - 3.).abs() < 1e-5),
                        _ => panic!("wrong shape"),
                    }
                }
            }
            Ok::<_, String>(())
        })
        .unwrap();
    assert!(expected.is_empty());
}

#[test]
fn rejected_creation_preserves_redo_and_reports_parent_shear() {
    let reg = registry();
    let mut doc = Document::new(&reg);
    doc.add().unwrap();
    let parent = doc.selected.unwrap();
    doc.edit_field(parent, "scale", "(2,3,4)").unwrap();
    doc.add_primitive(Cube, false).unwrap();
    let child = doc.selected.unwrap();
    doc.edit_field(child, "rotation", "(0,0.3,0,1)").unwrap();
    doc.add_primitive(Sphere, false).unwrap();
    let visual = doc.selected.unwrap();
    doc.history(false);
    let before = doc.truth().to_ron().unwrap();
    let revision = doc.revision();
    let mut ui = Hierarchy::new(doc);
    ui.preferences = Preferences::at(None);
    ui.preferences.colliders = true;
    for (id, shape, reason) in [(parent, Sphere, "uniform"), (child, Cube, "shear")] {
        ui.act(Action::Select(Some(id))).unwrap();
        assert!(
            ui.act(Action::CreatePrimitive(shape))
                .unwrap_err()
                .contains(reason)
        );
        assert_eq!(ui.document.selected, Some(id));
        assert_eq!(ui.document.truth().to_ron().unwrap(), before);
        assert_eq!(ui.document.revision(), revision);
    }
    ui.act(Action::Redo).unwrap();
    assert!(ui.document.truth().object(visual).is_some());
    assert!(ui.document.snapshot().is_ok());
}

#[test]
fn malformed_shape_is_named_in_preview_and_play() {
    let reg = registry();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bad.scene.ron");
    for property in ["", r#""shape": "capsule""#] {
        fs::write(
            &file,
            format!(
                r#"(schema_version:2,objects:{{
            "00000000-0000-0000-0000-000000000001":(
                object_type:(name:"rgine.primitive",version:1),parent:None,properties:{{{property}}}
            )}})"#
            ),
        )
        .unwrap();
        let mut doc = Document::new(&reg);
        doc.open(&file).unwrap();
        let mut preview = Preview::new();
        assert!(preview.update(&doc, None).unwrap().contains("shape"));
        assert!(doc.snapshot().unwrap_err().contains("shape"));
    }
}

#[test]
fn failed_preference_write_keeps_creation_visual_only() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    fs::write(&file, "not a directory").unwrap();
    let mut prefs = Preferences::at(Some(file.join("setting.ron")));
    assert!(prefs.toggle().is_err());
    assert!(!prefs.colliders);
}
