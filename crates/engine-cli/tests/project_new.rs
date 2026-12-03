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
    #[derive(Deserialize)]
    struct Manifest {
        editor: Editor,
    }
    #[derive(Deserialize)]
    struct Editor {
        scene: Option<PathBuf>,
    }
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("empty game");
    let output = create(&engine(), "empty", &project);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let manifest: Manifest =
        ron::from_str(&fs::read_to_string(project.join("project.ron")).unwrap()).unwrap();
    let scene = project.join(manifest.editor.scene.unwrap());
    let contents = fs::read_to_string(scene).unwrap();
    let registry = Default::default();
    let truth = engine_scene::Truth::from_ron(&registry, &contents).unwrap();
    assert_eq!(truth.objects().count(), 0);
    assert!(!project.join("Cargo.toml").exists());
    assert!(!project.join("src").exists());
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
