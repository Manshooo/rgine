use super::*;
mod subsystems;
use crate::document::{Document, registry};
use engine_ecs::Component;
use engine_scene::CompiledScene;
use engine_scene::project::ProjectNode;

#[derive(Component, Debug)]
struct Simulated(f64);

// The parent launches this test executable as a native game. libtest accepts
// the appended snapshot path as a second test-name filter.
#[test]
fn native_game() {
    let Some(path) = std::env::args_os()
        .next_back()
        .map(PathBuf::from)
        .filter(|p| p.file_name().is_some_and(|n| n == "play.ron"))
    else {
        return;
    };
    let scene: CompiledScene<ProjectNode> =
        ron::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let world = scene
        .instantiate(|world, entity, node, _| {
            if node.name.as_deref() == Some("Edited") {
                let fields = node.components.values().next().unwrap();
                assert_eq!(fields.values().next(), Some(&ProjectValue::Number(17.0)));
                world.insert(entity, Simulated(17.0)).unwrap();
            }
            Ok::<_, String>(())
        })
        .unwrap();
    let mut changed = 0;
    world.query::<&mut Simulated>().for_each(|_, value| {
        value.0 += 1.0;
        changed += 1;
    });
    assert_eq!(changed, 1);
}

#[test]
fn standalone_play_launches_without_a_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = dir.path().join("project.ron");
    fs::write(
        &manifest,
        "(schema_version: 1, editor: (play: Some((executable: \"unused\", standalone: true))))",
    )
    .unwrap();
    let mut project = Project::open(&manifest).unwrap();
    project
        .save_setting(
            Setting::Arguments,
            r#"["--exact", "project::tests::native_game"]"#,
        )
        .unwrap();
    let launch = project.play.as_mut().unwrap();
    launch.executable = std::env::current_exe().unwrap();
    let mut play = project.start(|| panic!("standalone snapshot")).unwrap();
    assert!(play.child.wait().unwrap().success());
    assert!(play.output().unwrap().contains("1 passed"));
    assert!(!play._directory.path().join("play.ron").exists());
}

#[test]
fn two_projects_edit_save_reopen_and_restart_native_worlds() {
    let registry = registry();
    let mut doc = Document::new(&registry);
    for (fixture, component) in [("puzzle", "Tile"), ("racer", "Vehicle")] {
        let dir = tempfile::tempdir().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("projects")
            .join(fixture);
        let scene = dir.path().join("level.scene.ron");
        let manifest = dir.path().join("project.ron");
        fs::copy(source.join("level.scene.ron"), &scene).unwrap();
        fs::copy(source.join("project.ron"), &manifest).unwrap();
        doc.open(&manifest).unwrap();
        assert_eq!(doc.project.components.len(), 1);
        assert!(doc.project.components.contains_key(component));
        doc.selected = None;
        doc.add().unwrap();
        let id = doc.selected.unwrap();
        doc.rename(id, "Edited").unwrap();
        doc.update_component(id, 0, None).unwrap();
        doc.update_component(id, 0, Some((0, "17"))).unwrap();
        assert!(doc.update_component(id, 0, Some((0, "NaN"))).is_err());
        doc.save(&scene).unwrap();
        doc.open(&manifest).unwrap();
        assert_eq!(doc.name(id), "Edited");
        let original = doc.truth().to_ron().unwrap();
        let saved = fs::read(&scene).unwrap();
        let launch = doc.project.play.as_mut().unwrap();
        assert_eq!(launch.args, [fixture]);
        launch.executable = std::env::current_exe().unwrap();
        launch.args = vec!["--exact".into(), "project::tests::native_game".into()];
        for _ in 0..2 {
            let mut play = doc.project.start(|| doc.snapshot()).unwrap();
            assert!(play.child.wait().unwrap().success());
            let snapshot_dir = play._directory.path().to_owned();
            drop(play);
            assert!(!snapshot_dir.exists());
            assert_eq!(doc.truth().to_ron().unwrap(), original);
            assert_eq!(fs::read(&scene).unwrap(), saved);
            assert!(!doc.is_dirty());
        }
        doc.open(&scene).unwrap();
        assert!(doc.project.components.contains_key(component));
        let standalone = tempfile::tempdir().unwrap();
        let path = standalone.path().join("bare.scene.ron");
        fs::copy(&scene, &path).unwrap();
        doc.open(&path).unwrap();
        assert!(doc.project.components.is_empty());
    }
}
