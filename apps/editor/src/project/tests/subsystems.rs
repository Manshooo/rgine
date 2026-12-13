use super::*;
use crate::systems::Section;
use engine_asset::AssetGuid;
use std::time::{Duration, Instant};

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("projects/racer");
    fs::create_dir(dir.path().join("assets")).unwrap();
    for path in [
        "project.ron",
        "level.scene.ron",
        "assets/marker.prefab.ron",
        "assets/marker.prefab.ron.meta",
        "assets/start.wav",
        "assets/start.wav.meta",
    ] {
        fs::copy(source.join(path), dir.path().join(path)).unwrap();
    }
    dir
}

#[test]
fn prefab_and_systems_round_trip_through_the_game_snapshot() {
    let registry = registry();
    let dir = fixture();
    let mut doc = Document::new(&registry);
    doc.open(dir.path()).unwrap();
    let guid: AssetGuid = "e55c7bcb-2f5a-43ad-a3fc-de5274331587".parse().unwrap();
    doc.place_prefab(guid).unwrap();
    let instance = doc.selected.unwrap();
    doc.override_prefab(instance, "name", "Finish marker")
        .unwrap();
    doc.override_prefab(instance, "position", "(2,3,0)")
        .unwrap();
    doc.selected = None;
    doc.add().unwrap();
    let node = doc.selected.unwrap();
    for (section, _) in Section::ALL {
        for &(field, initial) in section.fields() {
            if field != "audio" {
                doc.edit_field(node, field, initial).unwrap();
            }
        }
    }
    let clip: AssetGuid = "b28be7b4-1422-4689-b41f-c2b2baba5b14".parse().unwrap();
    doc.edit_field(node, "audio", &ron::to_string(&clip).unwrap())
        .unwrap();
    doc.edit_field(node, "input", "KeyE").unwrap();
    let before = doc.truth().journal().len();
    for (key, bad) in [
        ("camera", "(near:2,far:1,fov_degrees:90)"),
        ("collider", "(half_extents:(-1,1,1),sensor:false)"),
        ("layout", "<ui>"),
        ("input", "UnknownKey"),
    ] {
        assert!(doc.edit_field(node, key, bad).is_err());
    }
    assert_eq!(doc.truth().journal().len(), before);
    doc.save(&dir.path().join("level.scene.ron")).unwrap();
    doc.open(dir.path()).unwrap();
    let source = dir.path().join("assets/marker.prefab.ron");
    let updated = fs::read_to_string(&source)
        .unwrap()
        .replace("0.6, 0.6, 0.6", "0.9, 0.9, 0.9");
    fs::write(&source, updated).unwrap();
    let snapshot: CompiledScene<ProjectNode> = ron::from_str(&doc.snapshot().unwrap()).unwrap();
    let mut found = 0;
    snapshot
        .instantiate(|_, _, data, _| {
            if data.id == instance.to_string() {
                assert_eq!(data.name.as_deref(), Some("Finish marker"));
                assert_eq!(data.position, Some([2., 3., 0.]));
                assert_eq!(data.scale, Some([0.9; 3]));
                found += 1;
            }
            if data.id == node.to_string() {
                let s = &data.systems;
                assert!(s.audio.as_ref().unwrap().ends_with("assets/start.wav"));
                assert_eq!(s.input.as_deref(), Some("KeyE"));
                assert!(
                    s.camera.is_some()
                        && s.body.is_some()
                        && s.collider.is_some()
                        && s.light.is_some()
                        && s.material.is_some()
                        && s.layout.is_some()
                        && s.style.is_some()
                );
                found += 1;
            }
            Ok::<_, String>(())
        })
        .unwrap();
    assert_eq!(found, 2);
    assert!(!doc.is_dirty());
    fs::remove_file(source).unwrap();
    assert!(doc.snapshot().unwrap_err().contains("marker.prefab.ron"));
}

#[test]
fn primitive_child_preserves_parent_mesh_and_game_fields() {
    let registry = registry();
    let dir = fixture();
    let assets = dir.path().join("assets");
    fs::write(
        assets.join("marker.gltf"),
        include_bytes!("../../../../../crates/asset/tests/fixtures/marker.gltf"),
    )
    .unwrap();
    fs::write(
        assets.join("marker.bin"),
        include_bytes!("../../../../../crates/asset/tests/fixtures/marker.bin"),
    )
    .unwrap();
    let mut doc = Document::new(&registry);
    doc.open(dir.path()).unwrap();
    let guid = doc.assets.entries(true)[0].0;
    doc.selected = None;
    doc.add().unwrap();
    let id = doc.selected.unwrap();
    doc.assign_mesh(id, "mesh", Some(guid)).unwrap();
    doc.update_component(id, 0, None).unwrap();
    let components = doc.component_values(id).unwrap();
    doc.add_primitive(engine_scene::PrimitiveShape::Plane, false)
        .unwrap();
    let child = doc.selected.unwrap();
    doc.save(&dir.path().join("level.scene.ron")).unwrap();
    doc.open(dir.path()).unwrap();
    let mut preview = crate::preview::Preview::new();
    assert_eq!(preview.update(&doc, Some([0, 0, 800, 600])), None);
    assert!(preview.diagnostics.is_empty(), "{:?}", preview.diagnostics);
    let scene: CompiledScene<PlayNode> = ron::from_str(&doc.snapshot().unwrap()).unwrap();
    let mut found = 0;
    scene
        .instantiate(|_, _, data, _| {
            if data.id == id.to_string() {
                assert_eq!(data.mesh, Some(guid.to_string()));
                assert_eq!(data.components, components);
                assert!(data.primitive.is_none());
                found += 1;
            } else if data.id == child.to_string() {
                assert!(data.mesh.is_none());
                assert!(data.primitive.as_ref().unwrap().collider.is_none());
                found += 1;
            }
            Ok::<_, String>(())
        })
        .unwrap();
    assert_eq!(found, 2);
}

#[test]
fn cooking_reports_gl_tf_import_failure_and_recovers_after_repair() {
    let registry = registry();
    let dir = fixture();
    let mut doc = Document::new(&registry);
    let assets = dir.path().join("assets");
    let mesh = assets.join("marker.gltf");
    fs::write(
        &mesh,
        include_bytes!("../../../../../crates/asset/tests/fixtures/marker.gltf"),
    )
    .unwrap();
    doc.open(dir.path()).unwrap();
    assert!(
        doc.assets
            .cook(dir.path())
            .unwrap_err()
            .contains("marker.bin")
    );
    fs::write(
        assets.join("marker.bin"),
        include_bytes!("../../../../../crates/asset/tests/fixtures/marker.bin"),
    )
    .unwrap();
    assert_eq!(doc.assets.cook(dir.path()).unwrap(), 1);
    assert_eq!(
        fs::read_dir(dir.path().join(".rgine/cooked"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn project_settings_preserve_other_fields_and_reject_stale_edits() {
    let dir = fixture();
    let path = dir.path().join("project.ron");
    let original = fs::read_to_string(&path).unwrap().replace(
        "schema_version: 1,",
        "schema_version: 1, extension: Variant(42), // keep this",
    );
    fs::write(&path, &original).unwrap();
    let mut p = Project::open(&path).unwrap();
    p.save_setting(Setting::Arguments, r#"["puzzle", "with spaces"]"#)
        .unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert_eq!(
        saved,
        original.replace(r#"args: ["racer"]"#, r#"args: ["puzzle","with spaces"]"#)
    );
    let reopened = Project::open(&path).unwrap();
    assert_eq!(reopened.play.unwrap().args, ["puzzle", "with spaces"]);
    fs::write(&path, "(schema_version:1)").unwrap();
    assert!(p.save_setting(Setting::Executable, "other").is_err());
    let mut empty = Project::open(&path).unwrap();
    empty
        .save_setting(Setting::Executable, "game host")
        .unwrap();
    empty
        .save_setting(Setting::Scene, "level.scene.ron")
        .unwrap();
    let reopened = Project::open(&path).unwrap();
    assert_eq!(reopened.scene.unwrap(), Path::new("level.scene.ron"));
    assert_eq!(reopened.play.unwrap().executable, Path::new("game host"));
}

#[test]
#[ignore = "requires a desktop GPU and a built project_game example"]
fn native_racer_contact_ui_reload_and_frame_capture() {
    let registry = registry();
    let dir = fixture();
    let mut doc = Document::new(&registry);
    doc.open(dir.path()).unwrap();
    // Exercise the actual editor snapshot reader and both rendering paths
    // without interfering with the falling marker over the track.
    use engine_scene::PrimitiveShape::*;
    for (i, shape) in [Cube, Plane, Cylinder, Sphere].into_iter().enumerate() {
        for physical in [false, true] {
            doc.selected = None;
            doc.add_primitive(shape, physical).unwrap();
            let id = doc.selected.unwrap();
            let x = i as f32 * 1.25 - 1.875;
            let y = if physical { 2.5 } else { 1.25 };
            doc.edit_field(id, "translation", &format!("({x},{y},-2)"))
                .unwrap();
            doc.edit_field(id, "tint", "(0.2,0.7,0.4,1)").unwrap();
        }
    }
    doc.save(&dir.path().join("level.scene.ron")).unwrap();
    doc.open(dir.path()).unwrap();
    doc.selected = None;
    let executable = std::env::var_os("RGINE_TEST_PLAY_HOST")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/debug/examples")
                .join(format!("project_game{}", std::env::consts::EXE_SUFFIX))
        })
        .canonicalize()
        .unwrap();
    doc.project.play.as_mut().unwrap().executable = executable.clone();
    doc.project.tools.get_mut("profile").unwrap().executable = executable;
    doc.place_prefab("e55c7bcb-2f5a-43ad-a3fc-de5274331587".parse().unwrap())
        .unwrap();
    let vehicle = doc
        .hierarchy()
        .into_iter()
        .find(|r| doc.name(r.id) == "Vehicle")
        .unwrap()
        .id;
    doc.edit_field(vehicle, "input", "KeyE").unwrap();
    let mut play = doc.project.start(|| doc.snapshot()).unwrap();
    let mut log = String::new();
    let wait_for = |play: &mut Play, log: &mut String, needle: &str| {
        let start = Instant::now();
        loop {
            log.push_str(&play.output().unwrap());
            if log.contains(needle) {
                break;
            }
            if let Some(status) = play.status().unwrap() {
                log.push_str(&play.output().unwrap());
                assert!(status.success() && log.contains(needle), "{needle}: {log}");
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(25), "{needle}: {log}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    wait_for(&mut play, &mut log, "Contact");
    assert!(log.contains("Advance = KeyE"));
    doc.edit_field(
        vehicle,
        "layout",
        r#"<ui><panel><label text="Lap two" /></panel></ui>"#,
    )
    .unwrap();
    play.reload(&doc.snapshot().unwrap()).unwrap();
    wait_for(&mut play, &mut log, "Reloaded game UI");
    drop(play);
    let mut profile = doc.project.tool("profile", || doc.snapshot()).unwrap();
    let mut log = String::new();
    wait_for(&mut profile, &mut log, "Captured 120 frames");
    assert!(profile.child.wait().unwrap().success());
    assert!(
        dir.path()
            .join(".rgine/profile.json")
            .metadata()
            .unwrap()
            .len()
            > 1000
    );
}
