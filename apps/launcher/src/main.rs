use engine_cli::projects::{read_projects, remember, state_dir};
use std::{
    env,
    ffi::OsString,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

mod engines;

const USAGE: &str = "engine-launcher list | new [<directory>] --engine <checkout> [--template <id>] | open <directory> | reopen <number> | select-engine <directory> <engine-editor>";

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
        [cmd, args @ ..] if cmd == "new" => {
            let (args, selected) = match args.split_last_chunk::<2>() {
                Some((base, [flag, id])) if flag == "--template" => (
                    base,
                    Some(id.to_str().ok_or("Expected a UTF-8 template ID")?),
                ),
                _ => (args, None),
            };
            let (path, engine) = match args {
                [flag, engine] if flag == "--engine" => (None, engine),
                [path, flag, engine] if flag == "--engine" => (Some(path), engine),
                _ => return Err(USAGE.into()),
            };
            let template = match (selected, path) {
                (Some(id), _) => id,
                (None, Some(_)) => "platformer-3d",
                (None, None) => prompt_template()?,
            };
            let path = match path {
                Some(path) => PathBuf::from(path),
                None => engine_cli::prompt_directory()?,
            };
            (
                engine_cli::create_project(engine.as_ref(), template, &path)?,
                Some(engine),
            )
        }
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

fn prompt_template() -> io::Result<&'static str> {
    for (index, (id, label)) in engine_cli::PROJECT_TEMPLATES.iter().enumerate() {
        eprintln!("{}  {label} ({id})", index + 1);
    }
    let mut line = String::new();
    loop {
        eprint!("Project template: ");
        io::stderr().flush()?;
        line.clear();
        if io::stdin().read_line(&mut line)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Project creation cancelled",
            ));
        }
        let id = line.trim();
        if let Some((id, _)) = id
            .parse::<usize>()
            .ok()
            .and_then(|index| index.checked_sub(1))
            .and_then(|index| engine_cli::PROJECT_TEMPLATES.get(index))
            .or_else(|| {
                engine_cli::PROJECT_TEMPLATES
                    .iter()
                    .find(|(name, _)| *name == id)
            })
        {
            return Ok(id);
        }
        eprintln!("Enter a template number or ID.");
    }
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
