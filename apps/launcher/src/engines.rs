use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use semver::Version;
use serde::Deserialize;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Selections = BTreeMap<PathBuf, PathBuf>;

fn selections(dir: &Path) -> Result<Selections> {
    let file = dir.join("engines.ron");
    match fs::read_to_string(&file) {
        Ok(data) => ron::from_str(&data).map_err(|e| format!("{}: {e}", file.display()).into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Selections::new()),
        Err(e) => Err(format!("{}: {e}", file.display()).into()),
    }
}

pub fn selected(dir: &Path, manifest: &Path) -> Result<Option<PathBuf>> {
    Ok(selections(dir)?.remove(manifest))
}

pub fn save(dir: &Path, manifest: &Path, editor: &Path) -> Result<()> {
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("projects.lock"))?;
    lock.lock()?;
    let mut selections = selections(dir)?;
    selections.insert(manifest.into(), editor.into());
    let staged = tempfile::NamedTempFile::new_in(dir)?;
    fs::write(staged.path(), ron::to_string(&selections)?)?;
    staged.persist(dir.join("engines.ron"))?;
    Ok(())
}

#[derive(Deserialize)]
struct Project {
    engine_version: String,
}

fn installed_version(editor: &Path) -> Result<Version> {
    // Pre-version-query editors reject two arguments before initializing a window.
    let output = Command::new(editor)
        .args(["--version", "--format=plain"])
        .output()?;
    if !output.status.success() {
        return Err(format!("version check returned {}", output.status).into());
    }
    let line = std::str::from_utf8(&output.stdout)?.trim();
    let version = line
        .strip_prefix("engine-editor ")
        .ok_or("unrecognized editor version response")?;
    Ok(Version::parse(version)?)
}

pub fn verify(manifest: &Path, editor: &Path) -> Result<Version> {
    let project: Project = ron::from_str(&fs::read_to_string(manifest)?)
        .map_err(|e| format!("{}: {e}", manifest.display()))?;
    let requested = project.engine_version;
    let diagnostic = |cause: String| {
        format!(
            "{} requests engine {requested}. {}: {cause}. Use engine-launcher select-engine <directory> <engine-editor> to select a compatible installation.",
            manifest.display(),
            editor.display()
        )
    };
    let version = installed_version(editor).map_err(|e| diagnostic(e.to_string()))?;
    let series = format!("{}.{}", version.major, version.minor);
    if requested != version.to_string() && (requested != series || !version.pre.is_empty()) {
        return Err(diagnostic(format!("installed engine is {version}")).into());
    }
    Ok(version)
}
