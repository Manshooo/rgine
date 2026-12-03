#![cfg(any(
    windows,
    target_os = "macos",
    all(target_os = "linux", target_arch = "x86_64")
))]

use std::{env, fs, process::Command};

#[test]
fn packages_a_runnable_binary_with_its_payloads() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    let dist = temp.path().join("dist");
    fs::create_dir_all(project.join("src")).unwrap();
    fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"example-game\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::write(
        project.join("src/main.rs"),
        r#"
fn main() {
    let exe = std::env::current_exe().unwrap();
    let dist = exe.parent().unwrap();
    assert_eq!(std::fs::read(dist.join("game.pak")).unwrap(), b"archive");
    assert_eq!(std::fs::read(dist.join("config/rules.ron")).unwrap(), b"rules");
}
"#,
    )
    .unwrap();
    fs::write(
        project.join("build.rs"),
        r##"
fn main() {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    assert_eq!(std::env::var("RGINE_PACKAGE_BUILD").unwrap(), "1");
    std::fs::write(out.join("payload"), b"archive").unwrap();
    std::fs::write(out.join("rules"), b"rules").unwrap();
    std::fs::write(out.join("package-layout.ron"),
        r#"[("game.pak", "payload"), ("config/rules.ron", "rules")]"#).unwrap();
}
"##,
    )
    .unwrap();

    let target = match (env::consts::OS, env::consts::ARCH) {
        ("windows", _) => "windows-x64",
        ("linux", "x86_64") => "linux-x64",
        ("macos", "x86_64") => "macos-x64",
        ("macos", "aarch64") => "macos-arm64",
        _ => unreachable!(),
    };
    let package = || {
        Command::new(env!("CARGO_BIN_EXE_engine-cli"))
            .env("CARGO_TARGET_DIR", temp.path().join("target"))
            .arg("package")
            .arg(&project)
            .args(["--target", target, "--out"])
            .arg(&dist)
            .output()
            .unwrap()
    };
    let output = package();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = package();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("output already exists"));

    let moved = temp.path().join("relocated package");
    fs::rename(&dist, &moved).unwrap();
    let exe = moved.join(format!("example-game{}", env::consts::EXE_SUFFIX));
    assert!(
        Command::new(exe)
            .current_dir(temp.path())
            .status()
            .unwrap()
            .success()
    );

    fs::write(
        project.join("src/main.rs"),
        "compile_error!(\"smoke sentinel\");",
    )
    .unwrap();
    let output = package();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(
        stderr.contains(target) && stderr.contains("smoke sentinel"),
        "{stderr}"
    );
    assert!(!dist.exists());
}

#[test]
fn android_package_reports_a_missing_sdk_without_creating_output() {
    let project = tempfile::tempdir().unwrap();
    let dist = project.path().join("dist");
    let output = Command::new(env!("CARGO_BIN_EXE_engine-cli"))
        .env_remove("ANDROID_HOME")
        .env_remove("ANDROID_SDK_ROOT")
        .arg("package")
        .arg(project.path())
        .args(["--target", "android-arm64", "--out"])
        .arg(&dist)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("android-arm64") && error.contains("ANDROID_HOME"),
        "{error}"
    );
    assert!(!dist.exists());
}
