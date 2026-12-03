use std::{
    collections::HashMap,
    env,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

mod android;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub const TARGETS: &str = "windows-x64|linux-x64|macos-x64|macos-arm64|android-arm64|android-x64";

/// Create a new distribution beside a temporary staging directory on the same volume.
pub fn run(project: &Path, target: &str, destination: &Path) -> Result<()> {
    let triple = match target {
        "windows-x64" if cfg!(windows) => "x86_64-pc-windows-msvc",
        "windows-x64" => return Err("windows-x64 packaging requires a Windows host".into()),
        "linux-x64" if cfg!(all(target_os = "linux", target_arch = "x86_64")) => {
            "x86_64-unknown-linux-gnu"
        }
        "linux-x64" => return Err("linux-x64 packaging requires an x86-64 Linux host".into()),
        "macos-x64" if cfg!(target_os = "macos") => "x86_64-apple-darwin",
        "macos-arm64" if cfg!(target_os = "macos") => "aarch64-apple-darwin",
        "macos-x64" | "macos-arm64" => return Err("macOS packaging requires a macOS host".into()),
        "android-arm64" => "aarch64-linux-android",
        "android-x64" => "x86_64-linux-android",
        _ => {
            return Err(
                format!("unsupported target {target}; available targets: {TARGETS}").into(),
            );
        }
    };
    // Keep the caller's path form for external tools such as Java on Windows.
    let project = std::path::absolute(project)?;
    let dest = std::path::absolute(destination)?;
    match dest.symlink_metadata() {
        Ok(_) => return Err(format!("output already exists: {}", dest.display()).into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let manifest = project.join("Cargo.toml");
    let android = match target {
        "android-arm64" => Some(android::Tools::find(&project, "arm64-v8a")?),
        "android-x64" => Some(android::Tools::find(&project, "x86_64")?),
        _ => None,
    };
    let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    let binary = if let Some(tools) = &android {
        tools.configure_build(&mut cargo, triple);
        None
    } else {
        let binary = desktop_binary(&manifest)?;
        cargo.args(["build", "--bin", &binary]);
        Some(binary)
    };
    let (artifact, output) = build(cargo, &manifest, triple, binary.as_deref())?;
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
    if let Some(tools) = android {
        let bundle = tempfile::tempdir_in(parent)?;
        let assets = bundle.path().join("assets");
        for (dest, source) in layout {
            let dest = engine_asset::relative_file(&dest)?
                .to_string_lossy()
                .replace('\\', "/");
            copy(
                &output.join(engine_asset::relative_file(&source)?),
                &assets,
                Path::new(&dest),
            )?;
        }
        tools.assemble(&project, bundle.path(), &artifact, staged.path())?;
    } else {
        let staged_exe = copy(
            &artifact,
            staged.path(),
            Path::new(artifact.file_name().ok_or("invalid executable filename")?),
        )?;
        fs::set_permissions(&staged_exe, fs::metadata(&artifact)?.permissions())
            .map_err(|e| format!("setting permissions on {}: {e}", staged_exe.display()))?;
        for (dest, source) in layout {
            copy(
                &output.join(engine_asset::relative_file(&source)?),
                staged.path(),
                &dest,
            )?;
        }
    }
    fs::rename(staged.path(), &dest).map_err(|e| format!("publishing {}: {e}", dest.display()))?;
    let _ = staged.keep();
    Ok(())
}

fn desktop_binary(manifest: &Path) -> Result<String> {
    let cargo: toml_edit::DocumentMut = fs::read_to_string(manifest)?.parse()?;
    let package = cargo.get("package").ok_or("missing Cargo package")?;
    Ok(package
        .get("default-run")
        .or_else(|| package.get("name"))
        .and_then(|v| v.as_str())
        .ok_or("missing Cargo binary name")?
        .to_owned())
}

fn build(
    mut cargo: Command,
    manifest: &Path,
    triple: &str,
    binary: Option<&str>,
) -> Result<(PathBuf, PathBuf)> {
    let project = manifest.parent().ok_or("missing project directory")?;
    let canonical_manifest = manifest.canonicalize()?;
    if project.join("Cargo.lock").is_file() {
        cargo.arg("--locked");
    }
    cargo
        .current_dir(project)
        .args([
            "--release",
            "--target",
            triple,
            "--message-format=json-render-diagnostics",
        ])
        .env("RGINE_PACKAGE_BUILD", "1");
    let output = cargo
        .output()
        .map_err(|e| format!("starting Cargo build: {e}"))?;
    let mut outputs = HashMap::new();
    let mut artifact = None;
    let mut diagnostics = String::new();
    for line in std::str::from_utf8(&output.stdout)?.lines() {
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let id = event["package_id"].as_str().unwrap_or("");
        match event["reason"].as_str() {
            Some("compiler-message") if !output.status.success() => {
                if let Some(rendered) = event["message"]["rendered"].as_str() {
                    diagnostics.push_str(rendered);
                }
            }
            Some("build-script-executed") => {
                if let Some(dir) = event["out_dir"].as_str() {
                    outputs.insert(id.to_owned(), PathBuf::from(dir));
                }
            }
            Some("compiler-artifact") => {
                if let Some(path) = artifact_path(&event, binary)
                    && let Some(cargo_manifest) = event["manifest_path"].as_str()
                    && Path::new(cargo_manifest).canonicalize()? == canonical_manifest
                {
                    artifact = Some((id.to_owned(), path.to_owned()));
                }
            }
            _ => {}
        }
    }
    if !output.status.success() {
        return Err(format!(
            "Cargo build for {triple} failed ({}):\n{diagnostics}{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let (id, artifact) = artifact.ok_or("Cargo did not report the game executable or library")?;
    let output = outputs
        .remove(&id)
        .ok_or("game build script did not report an output directory")?;
    Ok((artifact, output))
}

fn artifact_path(event: &serde_json::Value, binary: Option<&str>) -> Option<PathBuf> {
    match binary {
        Some(name) if event["target"]["name"] == name => {
            event["executable"].as_str().map(Into::into)
        }
        Some(_) => None,
        None => event["filenames"]
            .as_array()?
            .iter()
            .filter_map(serde_json::Value::as_str)
            .find(|name| name.ends_with(".so"))
            .map(Into::into),
    }
}

fn copy(source: &Path, root: &Path, relative: &Path) -> Result<PathBuf> {
    let to = root.join(engine_asset::relative_file(relative)?);
    fs::create_dir_all(to.parent().ok_or("missing destination parent")?)?;
    let mut input =
        fs::File::open(source).map_err(|e| format!("reading {}: {e}", source.display()))?;
    let mut file =
        fs::File::create_new(&to).map_err(|e| format!("staging {}: {e}", relative.display()))?;
    io::copy(&mut input, &mut file)?;
    Ok(to)
}
