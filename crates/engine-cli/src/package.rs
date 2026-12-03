use std::{
    collections::HashMap,
    env,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Create a new distribution beside a temporary staging directory on the same volume.
pub fn run(project: &Path, target: &str, destination: &Path) -> Result<()> {
    if target != "windows-x64" {
        return Err(format!("unsupported target {target}; available target: windows-x64").into());
    }
    if !cfg!(windows) {
        return Err("windows-x64 packaging requires a Windows host".into());
    }
    let project = project.canonicalize()?;
    let dest = std::path::absolute(destination)?;
    if dest.try_exists()? {
        return Err(format!("output already exists: {}", dest.display()).into());
    }
    let manifest = project.join("Cargo.toml");
    let cargo: toml_edit::DocumentMut = fs::read_to_string(&manifest)?.parse()?;
    let package = cargo.get("package").ok_or("missing Cargo package")?;
    let binary = package
        .get("default-run")
        .or_else(|| package.get("name"))
        .and_then(|v| v.as_str())
        .ok_or("missing Cargo binary name")?;
    let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    if project.join("Cargo.lock").is_file() {
        cargo.arg("--locked");
    }
    let output = cargo
        .current_dir(&project)
        .args([
            "build",
            "--release",
            "--target",
            "x86_64-pc-windows-msvc",
            "--message-format=json-render-diagnostics",
            "--bin",
            binary,
        ])
        .env("RGINE_PACKAGE_BUILD", "1")
        .output()
        .map_err(|e| format!("starting Cargo build: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "Cargo build failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }

    let mut outputs = HashMap::new();
    let mut artifact = None;
    for line in std::str::from_utf8(&output.stdout)?.lines() {
        let event: serde_json::Value = serde_json::from_str(line)?;
        let id = event["package_id"].as_str().unwrap_or("");
        match event["reason"].as_str() {
            Some("build-script-executed") => {
                if let Some(dir) = event["out_dir"].as_str() {
                    outputs.insert(id.to_owned(), PathBuf::from(dir));
                }
            }
            Some("compiler-artifact") if event["target"]["name"] == binary => {
                if let (Some(exe), Some(path)) = (
                    event["executable"].as_str(),
                    event["manifest_path"].as_str(),
                ) && Path::new(path).canonicalize()? == manifest
                {
                    artifact = Some((id.to_owned(), PathBuf::from(exe)));
                }
            }
            _ => {}
        }
    }
    let (id, exe) = artifact.ok_or("Cargo did not report the game executable")?;
    let output = outputs
        .get(&id)
        .ok_or("game build script did not report an output directory")?;
    let layout_path = output.join("package-layout.ron");
    let layout: Vec<(PathBuf, PathBuf)> =
        ron::from_str(&fs::read_to_string(&layout_path).map_err(|e| {
            format!(
                "reading {}: {e}; the project build script must emit the package layout",
                layout_path.display()
            )
        })?)?;
    let parent = dest.parent().ok_or("missing output parent")?;
    fs::create_dir_all(parent)?;
    let staged = tempfile::Builder::new()
        .prefix(".rgine-package-")
        .tempdir_in(parent)?;
    let copy = |source: &Path, relative: &Path| -> Result<()> {
        let to = staged.path().join(engine_asset::relative_file(relative)?);
        fs::create_dir_all(to.parent().ok_or("missing destination parent")?)?;
        let mut input =
            fs::File::open(source).map_err(|e| format!("reading {}: {e}", source.display()))?;
        let mut file = fs::File::create_new(&to)
            .map_err(|e| format!("staging {}: {e}", relative.display()))?;
        io::copy(&mut input, &mut file)?;
        Ok(())
    };
    copy(
        &exe,
        Path::new(exe.file_name().ok_or("invalid executable filename")?),
    )?;
    for (dest, source) in layout {
        copy(&output.join(engine_asset::relative_file(&source)?), &dest)?;
    }
    fs::rename(staged.path(), &dest).map_err(|e| format!("publishing {}: {e}", dest.display()))?;
    let _ = staged.keep();
    Ok(())
}
