use engine_cli::{
    projects::{read_projects, remember, state_dir},
    sdk::{self, Sdk},
};
use std::{
    env,
    ffi::OsString,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

mod engines;

const USAGE: &str = "engine-launcher list | new [<directory>] [--engine <checkout-or-sdk>] [--template <id>] | open <directory> | reopen <number> | select-sdk <directory> <sdk-directory> | select-engine <directory> <engine-editor>";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn run(args: &[OsString], interactive: bool) -> Result<()> {
    if matches!(args, [cmd] if cmd == "--version")
        || matches!(args, [cmd, format] if cmd == "--version" && format == "--format=plain")
    {
        println!("engine-launcher {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let dir = state_dir()?;
    let registry = dir.join("projects.ron");
    if let [cmd, project, root] = args
        && cmd == "select-sdk"
    {
        let manifest = manifest(Path::new(project))?;
        let project = manifest.parent().ok_or("Missing project directory")?;
        let version = sdk::project_version(project)?.ok_or("Project is not SDK-bound")?;
        let sdk = locate_sdk(Path::new(root), &version, &dir)?;
        println!("Selected SDK {} for {}.", sdk.version, project.display());
        return Ok(());
    }
    if let [cmd, project, editor] = args
        && cmd == "select-engine"
    {
        let manifest = manifest(Path::new(project))?;
        if sdk::project_version(manifest.parent().ok_or("Missing project directory")?)?.is_some() {
            return Err("Use select-sdk to choose an installation for an SDK project".into());
        }
        let editor = std::path::absolute(editor)?;
        let version = engines::verify(&manifest, &editor)?;
        engines::save(&dir, &manifest, &editor)?;
        println!("Selected engine {version} for {}.", manifest.display());
        return Ok(());
    }
    let (project, checkout) = match args {
        [] if Sdk::beside_executable()?.is_some() => return menu(&registry),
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
                [] => (None, None),
                [path] => (Some(path), None),
                [flag, engine] if flag == "--engine" => (None, Some(engine)),
                [path, flag, engine] if flag == "--engine" => (Some(path), Some(engine)),
                _ => return Err(USAGE.into()),
            };
            let sdk = match engine {
                Some(engine) => Sdk::at(Path::new(engine))?,
                None => Sdk::beside_executable()?,
            };
            if sdk.is_none() && engine.is_none() {
                return Err("Specify --engine <checkout> or run the launcher from an SDK".into());
            }
            let template = match (selected, path) {
                (Some(id), _) => id,
                (None, Some(_)) => "platformer-3d",
                (None, None) => prompt_template()?,
            };
            let path = match path {
                Some(path) => PathBuf::from(path),
                None => engine_cli::prompt_directory()?,
            };
            if let Some(sdk) = sdk {
                let project = sdk.create_project(template, &path)?;
                sdk.remember(&dir)?;
                (project, None)
            } else {
                let checkout = engine.ok_or("Missing engine checkout")?;
                (
                    engine_cli::create_project(checkout.as_ref(), template, &path)?,
                    Some(checkout),
                )
            }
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
    let project = manifest.parent().ok_or("Missing project directory")?;
    if let Some(version) = sdk::project_version(project)? {
        let sdk = match Sdk::resolve(&dir, &version, Sdk::beside_executable()?) {
            Ok(sdk) => sdk,
            Err(error) if interactive => {
                eprintln!("{error}");
                let root = engine_cli::prompt_path("Matching SDK directory")?;
                locate_sdk(&root, &version, &dir)?
            }
            Err(error) => return Err(error),
        };
        sdk.verify_tools()?;
        sdk.remember(&dir)?;
        remember(&dir, project)?;
        return open_editor(&sdk.tool("engine-editor"), &manifest);
    }
    remember(&dir, project)?;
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
    open_editor(&editor, &manifest)
}

fn locate_sdk(root: &Path, version: &semver::Version, state: &Path) -> Result<Sdk> {
    let sdk = Sdk::at(root)?.ok_or_else(|| format!("No sdk.ron in {}", root.display()))?;
    sdk.require_version(version)?;
    sdk.verify_tools()?;
    sdk.remember(state)?;
    Ok(sdk)
}

fn open_editor(editor: &Path, manifest: &Path) -> Result<()> {
    let status = Command::new(editor).arg(manifest).status().map_err(|e| {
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

fn menu(registry: &Path) -> Result<()> {
    loop {
        println!("rgine {}", env!("CARGO_PKG_VERSION"));
        list(registry)?;
        eprintln!("N  New project    O  Open a project folder    Q  Quit");
        eprint!("Choose an action or project number: ");
        io::stderr().flush()?;
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            return Ok(());
        }
        let choice = line.trim();
        let result = match choice {
            "n" | "N" => run(&["new".into()], true),
            "o" | "O" => engine_cli::prompt_directory()
                .map_err(Into::into)
                .and_then(|path| run(&["open".into(), path.into_os_string()], true)),
            "q" | "Q" => return Ok(()),
            "" => continue,
            _ => run(&["reopen".into(), choice.into()], true),
        };
        if let Err(error) = result {
            eprintln!("{error}");
        }
    }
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

fn manifest(project: &Path) -> std::result::Result<PathBuf, String> {
    let path = project.join("project.ron");
    path.canonicalize()
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn list(registry: &Path) -> Result<()> {
    for (index, path) in read_projects(registry)?.iter().enumerate() {
        println!("{}\t{}", index + 1, path.display());
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(&env::args_os().skip(1).collect::<Vec<_>>(), false) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
