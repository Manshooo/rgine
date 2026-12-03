use engine_cli::projects::{read_projects, remember, state_dir};
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

const USAGE: &str = "engine-launcher list | new [<directory>] --engine <checkout> | open <directory> | reopen <number>";

fn run(args: &[OsString]) -> Result<(), Box<dyn std::error::Error>> {
    let dir = state_dir()?;
    let registry = dir.join("projects.ron");
    let project = match args {
        [] => return list(&registry),
        [cmd] if cmd == "list" => return list(&registry),
        [cmd, flag, engine] if cmd == "new" && flag == "--engine" => engine_cli::create_project(
            engine.as_ref(),
            "platformer-3d",
            &engine_cli::prompt_directory()?,
        )?,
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
