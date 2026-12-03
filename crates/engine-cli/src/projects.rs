use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

pub fn state_dir() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("RGINE_LAUNCHER_HOME") {
        return ensure_directory(PathBuf::from(path));
    }
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    ensure_directory(
        base.ok_or("Set RGINE_LAUNCHER_HOME to a writable directory")?
            .join("rgine/launcher"),
    )
}

fn ensure_directory(dir: PathBuf) -> Result<PathBuf, String> {
    fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    Ok(dir)
}

pub fn read_projects(file: &Path) -> Result<Vec<PathBuf>, String> {
    match fs::read_to_string(file) {
        Ok(data) => ron::from_str(&data).map_err(|e| format!("{}: {e}", file.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

pub fn remember(dir: &Path, project: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("projects.lock"))?;
    lock.lock()?;
    let file = dir.join("projects.ron");
    let mut projects = read_projects(&file)?;
    if !projects.iter().any(|p| p == project) {
        projects.push(project.to_owned());
        let staged = tempfile::NamedTempFile::new_in(dir)?;
        fs::write(staged.path(), ron::to_string(&projects)?)?;
        staged.persist(file)?;
    }
    Ok(())
}
