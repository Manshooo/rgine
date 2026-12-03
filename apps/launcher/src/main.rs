use engine_cli::projects::{read_projects, remember, state_dir};
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

mod engines;

const USAGE: &str = "engine-launcher list | new [<directory>] --engine <checkout> | open <directory> | reopen <number> | select-engine <directory> <engine-editor>";

fn run(args: &[OsString]) -> Result<(), Box<dyn std::error::Error>> {
    let dir = state_dir()?;
    let registry = dir.join("projects.ron");
    if let [cmd, project, editor] = args
        && cmd == "select-engine"
    {
        let manifest = manifest(Path::new(project))?;
        let editor = std::path::absolute(editor)?;
        let version = engines::verify(&manifest, &editor)?;
        engines::save(&dir, &manifest, &editor)?;
        println!("Selected engine {version} for {}.", manifest.display());
        return Ok(());
    }
    let (project, checkout) = match args {
        [] => return list(&registry),
        [cmd] if cmd == "list" => return list(&registry),
        [cmd, flag, engine] if cmd == "new" && flag == "--engine" => {
            let path = engine_cli::prompt_directory()?;
            (
                engine_cli::create_project(engine.as_ref(), "platformer-3d", &path)?,
                Some(engine),
            )
        }
        [cmd, path, flag, engine] if cmd == "new" && flag == "--engine" => (
            engine_cli::create_project(engine.as_ref(), "platformer-3d", path.as_ref())?,
            Some(engine),
        ),
        [cmd, path] if cmd == "open" => (PathBuf::from(path), None),
        [cmd, number] if cmd == "reopen" => {
            let index = number
                .to_str()
                .and_then(|s| s.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(1))
                .ok_or("Expected a project number from list")?;
            let project = read_projects(&registry)?
                .get(index)
                .cloned()
                .ok_or("Unknown project number")?;
            (project, None)
        }
        _ => return Err(USAGE.into()),
    };
    let manifest = manifest(&project)?;
    remember(&dir, manifest.parent().ok_or("Missing project directory")?)?;
    let editor_name = format!("engine-editor{}", env::consts::EXE_SUFFIX);
    let editor = if let Some(checkout) = checkout
        && env::var_os("RGINE_EDITOR").is_none()
    {
        let checkout = Path::new(checkout).canonicalize()?;
        let profile = if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        };
        let editor = checkout.join("target").join(profile).join(editor_name);
        engines::save(&dir, &manifest, &editor)?;
        editor
    } else if let Some(editor) = engines::selected(&dir, &manifest)? {
        editor
    } else if let Some(editor) = env::var_os("RGINE_EDITOR") {
        PathBuf::from(editor)
    } else {
        env::current_exe()?.with_file_name(editor_name)
    };
    engines::verify(&manifest, &editor)?;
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

fn manifest(project: &Path) -> Result<PathBuf, String> {
    let path = project.join("project.ron");
    path.canonicalize()
        .map_err(|error| format!("{}: {error}", path.display()))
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
