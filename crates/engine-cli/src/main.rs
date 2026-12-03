use std::{env, path::Path, process::ExitCode};

mod merge;
mod migrate;
mod package;

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let command = args.next();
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
            [template, flag, engine] if flag == "--engine" => (template, None, engine),
            [template, path, flag, engine] if flag == "--engine" => (template, Some(path), engine),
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
            let project = engine_cli::create_project(Path::new(engine), template, &destination)?;
            let registration_error = |error: String| {
                format!(
                    "Created {} but could not register it: {error}",
                    project.display()
                )
            };
            let dir = engine_cli::projects::state_dir().map_err(&registration_error)?;
            engine_cli::projects::remember(&dir, &project)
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
    println!("rgine engine-cli 0.1.0 - bootstrap");
    println!("Commands: new, merge, migrate, package");
    println!("Commands planned: run, build, doctor");
    ExitCode::SUCCESS
}

fn new_usage() -> ExitCode {
    eprintln!("usage: engine-cli new <template> [<project-directory>] --engine <engine-checkout>");
    for (id, label) in engine_cli::PROJECT_TEMPLATES {
        eprintln!("  {id}: {label}");
    }
    ExitCode::from(2)
}
