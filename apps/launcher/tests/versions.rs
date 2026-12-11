use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[test]
fn selects_revalidates_and_repairs_a_project_installation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let game = root.join("local game");
    fs::create_dir(&game).unwrap();
    let manifest = game.join("project.ron");
    fs::write(&manifest, r#"(engine_version: "0.1")"#).unwrap();

    // Each fixture executable reports its installation version and records the
    // manifest passed to its normal entry point without opening a GUI in CI.
    let source = root.join("editor.rs");
    fs::write(&source, r#"
        use std::{env, fs};
        fn main() {
            let exe = env::current_exe().unwrap();
            let arg = env::args_os().nth(1).unwrap();
            if arg == "--version" {
                println!("engine-editor {}", fs::read_to_string(exe.with_extension("version")).unwrap());
            } else {
                fs::write(exe.with_extension("opened"), arg.to_str().unwrap()).unwrap();
            }
        }
    "#).unwrap();
    let first = root.join(format!("editor-a{}", env::consts::EXE_SUFFIX));
    let second = root.join(format!("editor-b{}", env::consts::EXE_SUFFIX));
    assert!(
        Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg(source)
            .arg("-o")
            .arg(&first)
            .status()
            .unwrap()
            .success()
    );
    fs::copy(&first, &second).unwrap();
    fs::write(first.with_extension("version"), "0.1.0").unwrap();
    fs::write(second.with_extension("version"), "0.1.2").unwrap();
    let launcher = |args: &[&Path]| {
        Command::new(env!("CARGO_BIN_EXE_engine-launcher"))
            .args(args)
            .env("RGINE_LAUNCHER_HOME", root.join("state"))
            .env("RGINE_EDITOR", &first)
            .output()
            .unwrap()
    };
    let select = |editor: &Path| launcher(&["select-engine".as_ref(), &game, editor]);
    let open = || launcher(&["open".as_ref(), &game]);
    let reopen = || launcher(&["reopen".as_ref(), "1".as_ref()]);
    assert!(open().status.success());
    assert!(first.with_extension("opened").is_file());
    assert!(select(&second).status.success());
    assert!(reopen().status.success());
    assert_eq!(
        fs::read_to_string(second.with_extension("opened")).unwrap(),
        manifest.canonicalize().unwrap().to_str().unwrap()
    );

    fs::write(&manifest, r#"(engine_version: "0.1.2")"#).unwrap();
    let rejected = select(&first);
    assert!(!rejected.status.success());
    let error = String::from_utf8(rejected.stderr).unwrap();
    for expected in ["local game", "0.1.2", "0.1.0", "select-engine"] {
        assert!(error.contains(expected), "{error}");
    }
    assert!(reopen().status.success());
    fs::write(second.with_extension("version"), "0.2.0").unwrap();
    assert!(!reopen().status.success());
    fs::remove_file(second).unwrap();
    let missing = reopen();
    assert!(!missing.status.success());
    let error = String::from_utf8(missing.stderr).unwrap();
    for expected in ["local game", "editor-b", "0.1.2", "select-engine"] {
        assert!(error.contains(expected), "{error}");
    }
    fs::write(first.with_extension("version"), "0.1.2").unwrap();
    assert!(select(&first).status.success());
    assert!(reopen().status.success());
}

#[test]
fn sdk_projects_reopen_with_their_exact_version_after_relocation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let version = env!("CARGO_PKG_VERSION");
    let other_version = "9.0.0";
    let source = root.join("sdk-tool.rs");
    let mock = root.join(format!("sdk-tool{}", env::consts::EXE_SUFFIX));
    fs::write(
        &source,
        r#"
        use std::{env, fs};
        fn main() {
            let exe = env::current_exe().unwrap();
            let name = exe.file_stem().unwrap().to_str().unwrap();
            let sdk = exe.parent().unwrap().parent().unwrap();
            let version = fs::read_to_string(sdk.join("version")).unwrap();
            let arg = env::args_os().nth(1).unwrap();
            if arg == "--version" {
                println!("{name} {version}");
            } else {
                assert_eq!(name, "engine-editor");
                fs::write(sdk.join("opened"), arg.to_str().unwrap()).unwrap();
            }
        }
    "#,
    )
    .unwrap();
    assert!(
        Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg(&source)
            .arg("-o")
            .arg(&mock)
            .status()
            .unwrap()
            .success()
    );
    let install = |version: &str| {
        let sdk = root.join(format!("SDK {version}"));
        fs::create_dir_all(sdk.join("bin")).unwrap();
        fs::create_dir_all(sdk.join("templates/empty/assets")).unwrap();
        for tool in ["engine-launcher", "engine-editor", "engine-cli"] {
            let bin = binary(&sdk, tool);
            if tool == "engine-launcher" && version != other_version {
                fs::copy(env!("CARGO_BIN_EXE_engine-launcher"), bin).unwrap();
            } else {
                fs::copy(&mock, bin).unwrap();
            }
        }
        let host = format!("{}-{}", env::consts::OS, env::consts::ARCH);
        fs::write(sdk.join("sdk.ron"), format!(
            r#"(version: {version:?}, revision: "0123456789012345678901234567890123456789", host: {host:?})"#
        )).unwrap();
        fs::write(sdk.join("version"), version).unwrap();
        fs::write(
            sdk.join("Cargo.toml"),
            format!("[workspace.package]\nversion = {version:?}\n"),
        )
        .unwrap();
        fs::write(sdk.join("templates/empty/assets/level.scene.ron"), "").unwrap();
        for notice in ["LICENSE-APACHE", "LICENSE-MIT"] {
            fs::write(sdk.join(notice), "").unwrap();
        }
        sdk
    };
    let first = install(version);
    let second = install(other_version);
    let project = root.join("project");
    let other = root.join("other");
    let state = root.join("state");
    let launch = |sdk: &Path, state: &Path, args: &[&Path]| {
        Command::new(binary(sdk, "engine-launcher"))
            .args(args)
            .env("RGINE_LAUNCHER_HOME", state)
            .output()
            .unwrap()
    };
    let check = |output: Output| {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    let opened = |sdk: &Path| fs::read_to_string(sdk.join("opened")).unwrap();
    check(launch(
        &first,
        &state,
        &[
            "new".as_ref(),
            &project,
            "--template".as_ref(),
            "empty".as_ref(),
        ],
    ));
    check(launch(
        &first,
        &state,
        &[
            "new".as_ref(),
            &other,
            "--engine".as_ref(),
            &second,
            "--template".as_ref(),
            "empty".as_ref(),
        ],
    ));
    let manifest = project.join("project.ron");
    let tracked = fs::read(&manifest).unwrap();
    let bind = fs::read(state.join("sdks.ron")).unwrap();
    let rejected = launch(&first, &state, &["select-sdk".as_ref(), &project, &second]);
    assert!(!rejected.status.success());
    let diagnostic = String::from_utf8_lossy(&rejected.stderr);
    assert!(
        diagnostic.contains(version) && diagnostic.contains(other_version),
        "{diagnostic}"
    );
    assert_eq!(fs::read(state.join("sdks.ron")).unwrap(), bind);
    check(launch(&first, &state, &["reopen".as_ref(), "1".as_ref()]));
    assert_eq!(Path::new(&opened(&first)), manifest.canonicalize().unwrap());
    assert_eq!(
        Path::new(&opened(&second)),
        other.join("project.ron").canonicalize().unwrap()
    );
    let moved = root.join("moved SDK");
    fs::rename(first, &moved).unwrap();
    check(launch(&moved, &state, &["reopen".as_ref(), "1".as_ref()]));
    check(launch(
        &moved,
        &root.join("fresh state"),
        &["open".as_ref(), &project],
    ));
    assert_eq!(fs::read(&manifest).unwrap(), tracked);
    assert_eq!(
        engine_cli::sdk::project_version(&project)
            .unwrap()
            .unwrap()
            .to_string(),
        version
    );
}

fn binary(sdk: &Path, name: &str) -> PathBuf {
    sdk.join("bin")
        .join(format!("{name}{}", env::consts::EXE_SUFFIX))
}
