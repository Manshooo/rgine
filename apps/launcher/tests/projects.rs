use std::{fs, path::Path, process::Command};

#[test]
fn projects_survive_restart_and_editor_launch_failure() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("Local game");
    let state = temp.path().join("state");
    let launcher = |args: &[&Path]| {
        Command::new(env!("CARGO_BIN_EXE_engine-launcher"))
            .args(args)
            .env("RGINE_LAUNCHER_HOME", &state)
            .env("RGINE_EDITOR", temp.path().join("missing-editor"))
            .output()
            .unwrap()
    };
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let created = launcher(&["new".as_ref(), &project, "--engine".as_ref(), &engine]);
    let manifest = project.join("project.ron").canonicalize().unwrap();
    let assert_editor_path = |output: std::process::Output| {
        assert!(!output.status.success());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(manifest.to_str().unwrap()), "{error}");
        assert!(error.contains("missing-editor"), "{error}");
    };
    assert_editor_path(created);
    let asset = project.join("assets/tuning.ron");
    fs::write(&asset, "local edits").unwrap();
    assert_editor_path(launcher(&["reopen".as_ref(), "1".as_ref()]));
    assert_editor_path(launcher(&["open".as_ref(), &project]));
    let list = launcher(&["list".as_ref()]);
    assert!(list.status.success());
    assert_eq!(
        String::from_utf8(list.stdout).unwrap().trim_end(),
        format!("1\t{}", project.canonicalize().unwrap().display())
    );
    assert_eq!(fs::read_to_string(asset).unwrap(), "local edits");
    assert!(
        !launcher(&["reopen".as_ref(), "2".as_ref()])
            .status
            .success()
    );
}

#[test]
fn prompts_for_destination_and_uses_the_user_data_directory() {
    use std::{io::Write, process::Stdio};
    let temp = tempfile::tempdir().unwrap();
    let command = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_engine-launcher"));
        cmd.current_dir(temp.path())
            .env_remove("RGINE_LAUNCHER_HOME")
            .env("LOCALAPPDATA", temp.path())
            .env("XDG_DATA_HOME", temp.path())
            .env("RGINE_EDITOR", temp.path().join("missing-editor"));
        cmd
    };
    assert!(command().arg("list").output().unwrap().status.success());
    assert!(temp.path().join("rgine/launcher").is_dir());
    let mut child = command()
        .args(["new", "--engine"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all("1\n\nМоя игра\n".as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    let diagnostic = String::from_utf8(result.stderr).unwrap();
    assert!(diagnostic.contains("Empty Project") && diagnostic.contains("3D Platformer"));
    assert!(diagnostic.contains("Project directory:"));
    assert!(diagnostic.contains("missing-editor"), "{diagnostic}");
    let project = temp.path().join("Моя игра");
    assert!(project.join("project.ron").is_file());
    assert!(project.join("assets/level.scene.ron").is_file());
    assert!(!project.join("src").exists());
    let list = command().arg("list").output().unwrap();
    assert_eq!(
        String::from_utf8(list.stdout).unwrap().trim_end(),
        format!("1\t{}", project.canonicalize().unwrap().display())
    );
}
