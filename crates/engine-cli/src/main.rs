use engine_cli::{
    projects,
    sdk::{self, Sdk},
};
use std::{env, path::Path, process::ExitCode};

mod merge;
mod migrate;
mod package;

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let command = args.next();
    if command.as_deref().is_some_and(|c| c == "--version") {
        if args.next().is_some_and(|arg| arg != "--format=plain") || args.next().is_some() {
            eprintln!("usage: engine-cli --version [--format=plain]");
            return ExitCode::from(2);
        }
        println!("engine-cli {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if command.as_deref().is_some_and(|c| c == "prepare-sdk") {
        let args: Vec<_> = args.collect();
        if let [root, revision] = args.as_slice()
            && let Some(revision) = revision.to_str()
        {
            return report(sdk::prepare(Path::new(root), revision));
        }
        eprintln!("usage: engine-cli prepare-sdk <sdk-directory> <git-revision>");
        return ExitCode::from(2);
    }
    if command.as_deref().is_some_and(|c| c == "build") {
        let args: Vec<_> = args.collect();
        if let [project] = args.as_slice() {
            return report(build(Path::new(project)));
        }
        eprintln!("usage: engine-cli build <project-directory>");
        return ExitCode::from(2);
    }
    if command.as_deref().is_some_and(|c| c == "package") {
        let args: Vec<_> = args.collect();
        if let [project, flag, target, out, destination] = args.as_slice()
            && flag == "--target"
            && out == "--out"
            && let Some(target) = target.to_str()
        {
            return match package::run(project.as_ref(), target, destination.as_ref()) {
                Ok(()) => {
                    println!("Packaged {target} at {}", Path::new(destination).display());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("package {target}: {e}");
                    ExitCode::FAILURE
                }
            };
        }
        eprintln!(
            "usage: engine-cli package <project> --target <{}> --out <new-directory>",
            package::TARGETS
        );
        return ExitCode::from(2);
    }
    if command.as_deref().is_some_and(|command| command == "new") {
        let args: Vec<_> = args.collect();
        let (template, destination, engine) = match args.as_slice() {
            [template] => (template, None, None),
            [template, path] => (template, Some(path), None),
            [template, flag, engine] if flag == "--engine" => (template, None, Some(engine)),
            [template, path, flag, engine] if flag == "--engine" => {
                (template, Some(path), Some(engine))
            }
            _ => return new_usage(),
        };
        let Some(template) = template.to_str() else {
            return new_usage();
        };
        let create = || -> Result<_, Box<dyn std::error::Error>> {
            let destination = match destination {
                Some(path) => std::path::PathBuf::from(path),
                None => engine_cli::prompt_directory()?,
            };
            let sdk = match engine {
                Some(engine) => Sdk::at(Path::new(engine))?,
                None => Sdk::beside_executable()?,
            };
            let project = if let Some(sdk) = &sdk {
                sdk.create_project(template, &destination)?
            } else {
                let engine =
                    engine.ok_or("Specify --engine <checkout> or run the CLI from an SDK")?;
                engine_cli::create_project(Path::new(engine), template, &destination)?
            };
            let registration_error = |error: String| {
                format!(
                    "Created {} but could not register it: {error}",
                    project.display()
                )
            };
            let dir = projects::state_dir().map_err(&registration_error)?;
            if let Some(sdk) = sdk {
                sdk.remember(&dir)
                    .map_err(|e| registration_error(e.to_string()))?;
            }
            projects::remember(&dir, &project)
                .map_err(|error| registration_error(error.to_string()))?;
            Ok(project)
        };
        return match create() {
            Ok(project) => {
                println!("Created {template} project at {}.", project.display());
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    if command.as_deref().is_some_and(|command| command == "merge") {
        let args: Vec<_> = args.collect();
        let [base, current, other, path] = args.as_slice() else {
            eprintln!("usage: engine-cli merge <base> <current> <other> <scene-path>");
            return ExitCode::from(2);
        };
        if let Err(error) = merge::run(Path::new(base), Path::new(current), Path::new(other)) {
            eprintln!("{}: {error}", Path::new(path).display());
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    if command
        .as_deref()
        .is_some_and(|command| command == "migrate")
    {
        let args: Vec<_> = args.collect();
        let [project, output] = args.as_slice() else {
            eprintln!("usage: engine-cli migrate <project-directory> <output-directory>");
            return ExitCode::from(2);
        };
        return match migrate::run(Path::new(project), Path::new(output)) {
            Ok(0) => {
                println!("Project is up to date.");
                ExitCode::SUCCESS
            }
            Ok(count) => {
                println!(
                    "Migrated {count} scene or prefab files to {}.",
                    Path::new(output).display()
                );
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    println!("rgine engine-cli {} - bootstrap", env!("CARGO_PKG_VERSION"));
    println!("Commands: new, build, merge, migrate, package, prepare-sdk");
    ExitCode::SUCCESS
}

fn new_usage() -> ExitCode {
    eprintln!(
        "usage: engine-cli new <template> [<project-directory>] [--engine <checkout-or-sdk>]"
    );
    for (id, label) in engine_cli::PROJECT_TEMPLATES {
        eprintln!("  {id}: {label}");
    }
    ExitCode::from(2)
}

fn build(project: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let (mut cargo, config) = sdk::cargo_for_project(project)?;
    cargo.arg("build").current_dir(project);
    if config.is_some() {
        cargo
            .arg("--target-dir")
            .arg(std::path::absolute(project)?.join("target"));
    }
    if project.join("Cargo.lock").is_file() {
        cargo.arg("--locked");
    }
    let status = cargo.status().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!(
                "Could not start Cargo: {error}. Install Rust with rustup and reopen the editor."
            )
        } else {
            format!("Could not start Cargo: {error}")
        }
    })?;
    if !status.success() {
        return Err(format!("Cargo build failed ({status})").into());
    }
    Ok(())
}

fn report(result: Result<(), Box<dyn std::error::Error>>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
