use std::{env, fs, path::Path, process::Command};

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
