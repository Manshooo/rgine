use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde::Deserialize;

fn engine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn create(engine: &Path, template: &str, output: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_engine-cli"))
        .env(
            "RGINE_LAUNCHER_HOME",
            output.parent().unwrap().join("launcher-state"),
        )
        .arg("new")
        .arg(template)
        .arg(output)
        .arg("--engine")
        .arg(engine)
        .output()
        .unwrap()
}

#[test]
fn creates_a_standalone_platformer() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("Моя игра");
    let engine = engine();
    let output = create(&engine, "platformer-3d", &project);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let projects =
        engine_cli::projects::read_projects(&temp.path().join("launcher-state/projects.ron"))
            .unwrap();
    assert_eq!(projects, [project.canonicalize().unwrap()]);

    #[derive(Deserialize)]
    struct ProjectManifest {
        schema_version: u32,
        name: String,
        engine_version: String,
        game_id: String,
        editor: Editor,
    }
    #[derive(Deserialize)]
    struct Editor {
        play: Option<Play>,
    }
    #[derive(Deserialize)]
    struct Play {
        executable: PathBuf,
        standalone: bool,
    }

    let manifest: ProjectManifest =
        ron::from_str(&fs::read_to_string(project.join("project.ron")).unwrap()).unwrap();
    assert!(engine_asset::AssetGuid::parse_str(&manifest.game_id).is_ok());
    assert_eq!(manifest.schema_version, 1);
    assert_eq!(manifest.name, "Моя игра");
    assert_eq!(manifest.engine_version.split('.').count(), 2);
    let play = manifest.editor.play.unwrap();
    assert_eq!(play.executable, Path::new("target/debug/platformer-3d"));
    assert!(play.standalone);

    for file in [
        "build.rs",
        "android/AndroidManifest.xml",
        "package.ron",
        "assets/level.scene.ron",
        "assets/fonts/ABeeZee-Regular.ttf",
        "src/lib.rs",
    ] {
        assert_eq!(
            fs::read(project.join(file)).unwrap(),
            fs::read(engine.join("templates/platformer-3d").join(file)).unwrap()
        );
    }

    let metadata = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--offline",
            "--no-deps",
            "--format-version",
            "1",
        ])
        .current_dir(&project)
        .output()
        .unwrap();
    assert!(
        metadata.status.success(),
        "{}",
        String::from_utf8_lossy(&metadata.stderr)
    );
}

#[test]
fn creates_an_empty_editor_project() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("empty game");
    let output = create(&engine(), "empty", &project);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    assert_empty_scene(&project);
    assert!(!project.join("Cargo.toml").exists());
    assert!(!project.join("src").exists());
}

fn assert_empty_scene(project: &Path) {
    #[derive(Deserialize)]
    struct Manifest {
        editor: Editor,
    }
    #[derive(Deserialize)]
    struct Editor {
        scene: Option<PathBuf>,
    }
    let manifest: Manifest =
        ron::from_str(&fs::read_to_string(project.join("project.ron")).unwrap()).unwrap();
    let scene = project.join(manifest.editor.scene.unwrap());
    let contents = fs::read_to_string(scene).unwrap();
    let registry = Default::default();
    let truth = engine_scene::Truth::from_ron(&registry, &contents).unwrap();
    assert_eq!(truth.objects().count(), 0);
}

#[test]
#[ignore = "builds the generated Cargo projects; run explicitly in CI"]
fn builds_shipped_templates() {
    let temp = tempfile::tempdir().unwrap();
    let engine = engine().canonicalize().unwrap();
    for (id, name) in engine_cli::PROJECT_TEMPLATES {
        let project = temp.path().join(name);
        let output = create(&engine, id, &project);
        assert!(
            output.status.success(),
            "engine-cli new {id}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        if *id == "empty" {
            eprintln!("{name} ({id}): loading its generated scene");
            assert_empty_scene(&project);
            continue;
        }

        // Seed Cargo with the workspace versions. It updates this private copy
        // for the standalone project's smaller dependency tree.
        fs::copy(engine.join("Cargo.lock"), project.join("Cargo.lock")).unwrap();
        let mut build = Command::new(env!("CARGO"));
        build
            .current_dir(&project)
            .arg("build")
            .arg("--target-dir")
            .arg(engine.join("target"));
        eprintln!("{name} ({id}): {build:?}");
        let status = build.status().expect("start cargo build");
        assert!(status.success(), "{name} ({id}): {build:?} exited {status}");
    }
}

#[test]
fn rejects_invalid_requests_and_keeps_existing_files() {
    let temp = tempfile::tempdir().unwrap();
    let engine = engine();
    let project = temp.path().join("project");
    let output = create(&engine, "unknown", &project);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown project template"));
    assert!(!project.exists());

    fs::create_dir(&project).unwrap();
    let existing = project.join("Cargo.toml");
    fs::write(&existing, "user content").unwrap();
    let output = create(&engine, "platformer-3d", &project);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("destination already exists"));
    assert_eq!(fs::read_to_string(existing).unwrap(), "user content");
    assert_eq!(fs::read_dir(project).unwrap().count(), 1);
}

#[test]
fn cleans_up_after_a_copy_failure() {
    let temp = tempfile::tempdir().unwrap();
    let broken = temp.path().join("engine");
    let template = broken.join("templates/platformer-3d");
    fs::create_dir_all(&template).unwrap();
    let engine = engine();
    fs::copy(engine.join("Cargo.toml"), broken.join("Cargo.toml")).unwrap();
    fs::copy(
        engine.join("templates/platformer-3d/Cargo.toml"),
        template.join("Cargo.toml"),
    )
    .unwrap();

    let project = temp.path().join("project");
    let nested = template.join("project");
    let output = create(&broken, "platformer-3d", &nested);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("destination must be outside the template")
    );
    assert!(!nested.exists());

    let output = create(&broken, "platformer-3d", &project);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("build.rs"));
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
}
