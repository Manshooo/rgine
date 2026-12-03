use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

const USAGE: &str = "engine-launcher list | new <directory> --engine <checkout> | open <directory> | reopen <number>";

fn state_dir() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("RGINE_LAUNCHER_HOME") {
        return Ok(path.into());
    }
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    Ok(base
        .ok_or("Set RGINE_LAUNCHER_HOME to a writable directory")?
        .join("rgine/launcher"))
}

fn read_projects(file: &Path) -> Result<Vec<PathBuf>, String> {
    match fs::read_to_string(file) {
        Ok(data) => ron::from_str(&data).map_err(|e| format!("{}: {e}", file.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

fn remember(dir: &Path, project: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(dir)?;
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

fn run(args: &[OsString]) -> Result<(), Box<dyn std::error::Error>> {
    let dir = state_dir()?;
    let registry = dir.join("projects.ron");
    let project = match args {
        [] => return list(&registry),
        [cmd] if cmd == "list" => return list(&registry),
        [cmd, path, flag, engine] if cmd == "new" && flag == "--engine" => {
            engine_cli::create_project(engine.as_ref(), "platformer-3d", path.as_ref())?
        }
        [cmd, path] if cmd == "open" => PathBuf::from(path),
        [cmd, number] if cmd == "reopen" => {
            let index = number
                .to_str()
                .and_then(|s| s.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(1))
                .ok_or("Expected a project number from list")?;
            read_projects(&registry)?
                .get(index)
                .cloned()
                .ok_or("Unknown project number")?
        }
        _ => return Err(USAGE.into()),
    };
    let manifest = project
        .join("project.ron")
        .canonicalize()
        .map_err(|e| format!("{}: {e}", project.join("project.ron").display()))?;
    if !manifest.is_file() {
        return Err(format!("{} is not a file", manifest.display()).into());
    }
    remember(&dir, manifest.parent().ok_or("Missing project directory")?)?;
    let editor = match env::var_os("RGINE_EDITOR") {
        Some(path) => PathBuf::from(path),
        None => {
            env::current_exe()?.with_file_name(format!("engine-editor{}", env::consts::EXE_SUFFIX))
        }
    };
    let status = Command::new(&editor).arg(&manifest).status().map_err(|e| {
        format!(
            "Opening {} with {}: {e}",
            manifest.display(),
            editor.display()
        )
    })?;
    if !status.success() {
        return Err(format!("Editor exited with {status} for {}", manifest.display()).into());
    }
    Ok(())
}

fn list(registry: &Path) -> Result<(), Box<dyn std::error::Error>> {
    for (index, path) in read_projects(registry)?.iter().enumerate() {
        println!("{}\t{}", index + 1, path.display());
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(&env::args_os().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
