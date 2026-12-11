use std::{
    collections::BTreeMap,
    fmt::Display,
    fs, io,
    path::{Path, PathBuf},
};

use serde::Serialize;
use toml_edit::{DocumentMut, Item, Table, value};

pub const PROJECT_TEMPLATES: &[(&str, &str)] = &[
    ("empty", "Empty Project"),
    ("platformer-3d", "3D Platformer"),
];

const EMPTY_SCENE: &str = "assets/level.scene.ron";

#[derive(Serialize)]
struct ProjectManifest<'a> {
    schema_version: u32,
    name: &'a str,
    engine_version: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    sdk: bool,
    game_id: String,
    editor: EditorManifest,
}

#[derive(Serialize)]
struct EditorManifest {
    scene: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    play: Option<EditorPlay>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    tools: BTreeMap<&'static str, EditorTool>,
}

#[derive(Serialize)]
struct EditorTool {
    executable: &'static str,
    args: Vec<&'static str>,
}

#[derive(Serialize)]
struct EditorPlay {
    executable: &'static str,
    standalone: bool,
}

/// Copy a named template from the selected engine checkout into a new project directory.
///
/// The destination's parent must exist. The generated Cargo project uses the
/// selected checkout's engine crates through local path dependencies.
pub fn create_project(
    engine_root: &Path,
    template: &str,
    destination: &Path,
) -> Result<PathBuf, String> {
    create(engine_root, template, destination, None)
}

pub(crate) fn create(
    engine_root: &Path,
    template: &str,
    destination: &Path,
    sdk: Option<(&semver::Version, &Path)>,
) -> Result<PathBuf, String> {
    if !PROJECT_TEMPLATES.iter().any(|(id, _)| *id == template) {
        return Err(format!(
            "unknown project template {template:?}; available templates: {}",
            PROJECT_TEMPLATES
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let name = destination
        .file_name()
        .ok_or_else(|| at(destination, "expected a project directory name"))?;
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent = fs::canonicalize(parent).map_err(|error| at(parent, error))?;
    let output = parent.join(name);
    check_new_destination(&output)?;

    let engine = fs::canonicalize(engine_root).map_err(|error| at(engine_root, error))?;
    if sdk.is_some() && output.starts_with(&engine) {
        return Err(at(&output, "destination must be outside the SDK"));
    }
    let source = engine.join("templates").join(template);
    let source = fs::canonicalize(&source).map_err(|error| at(&source, error))?;
    if output.starts_with(&source) {
        return Err(at(&output, "destination must be outside the template"));
    }
    let workspace_path = engine.join("Cargo.toml");
    let checkout = read_manifest(&workspace_path)?;
    let workspace = checkout
        .get("workspace")
        .and_then(Item::as_table)
        .ok_or_else(|| at(&workspace_path, "expected an engine workspace"))?;
    let package = workspace
        .get("package")
        .and_then(Item::as_table)
        .ok_or_else(|| at(&workspace_path, "missing workspace.package"))?;
    let empty = template == "empty";
    let manifest = ProjectManifest {
        schema_version: 1,
        name: &name.to_string_lossy(),
        engine_version: match sdk {
            Some((version, _)) => version.to_string(),
            None => {
                let version = workspace_version(&checkout).map_err(|e| at(&workspace_path, e))?;
                format!("{}.{}", version.major, version.minor)
            }
        },
        sdk: sdk.is_some(),
        game_id: engine_asset::AssetGuid::new_v4().to_string(),
        editor: EditorManifest {
            scene: empty.then_some(EMPTY_SCENE),
            play: (!empty).then_some(EditorPlay {
                executable: "target/debug/platformer-3d",
                standalone: true,
            }),
            tools: if sdk.is_some() && !empty {
                sdk_tools()
            } else {
                BTreeMap::new()
            },
        },
    };
    let project_manifest = ron::ser::to_string_pretty(&manifest, ron::ser::PrettyConfig::default())
        .map_err(|error| at(&output, error))?;

    let staged = tempfile::Builder::new()
        .prefix(".rgine-new-")
        .tempdir_in(&parent)
        .map_err(|error| at(&parent, error))?;
    let project = staged.path();
    write(&project.join("project.ron"), &project_manifest)?;
    if !empty {
        let cargo = standalone_manifest(
            &engine,
            &source,
            workspace,
            package,
            sdk.map(|(version, _)| version),
        )?;
        write(&project.join("Cargo.toml"), &cargo)?;
        for entry in ["build.rs", "src"] {
            copy_entry(&source.join(entry), &project.join(entry))?;
        }
        let rules = source.join("package.ron");
        if rules.try_exists().map_err(|error| at(&rules, error))? {
            copy_entry(&rules, &project.join("package.ron"))?;
        }
        let android = source.join("android/AndroidManifest.xml");
        if android.try_exists().map_err(|error| at(&android, error))? {
            fs::create_dir(project.join("android")).map_err(|error| at(project, error))?;
            copy_entry(&android, &project.join("android/AndroidManifest.xml"))?;
        }
        copy_entry(
            &engine.join("rust-toolchain.toml"),
            &project.join("rust-toolchain.toml"),
        )?;
        if let Some((_, lockfile)) = sdk {
            copy_entry(lockfile, &project.join("Cargo.lock"))?;
        }
    }
    copy_entry(&source.join("assets"), &project.join("assets"))?;
    for entry in ["LICENSE-APACHE", "LICENSE-MIT"] {
        copy_entry(&engine.join(entry), &project.join(entry))?;
    }
    write(&project.join(".gitignore"), "/target\n.rgine/\n")?;

    check_new_destination(&output)?;
    fs::rename(project, &output).map_err(|error| at(&output, error))?;
    let _ = staged.keep();
    Ok(output)
}

fn sdk_tools() -> BTreeMap<&'static str, EditorTool> {
    let tool = |args: Vec<_>| EditorTool {
        executable: "{sdk-cli}",
        args,
    };
    let mut tools = BTreeMap::from([("build", tool(vec!["build", "."]))]);
    let target = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows-x64",
        ("linux", "x86_64") => "linux-x64",
        ("macos", "x86_64") => "macos-x64",
        ("macos", "aarch64") => "macos-arm64",
        _ => return tools,
    };
    tools.insert(
        "package",
        tool(vec![
            "package", ".", "--target", target, "--out", "{output}",
        ]),
    );
    tools
}

pub(crate) fn workspace_version(manifest: &DocumentMut) -> Result<semver::Version, String> {
    let version = manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("package"))
        .and_then(|package| package.get("version"))
        .and_then(Item::as_str)
        .ok_or("missing workspace.package.version")?;
    semver::Version::parse(version)
        .map_err(|error| format!("invalid engine version {version}: {error}"))
}

fn standalone_manifest(
    engine: &Path,
    template: &Path,
    engine_workspace: &Table,
    package: &Table,
    sdk_version: Option<&semver::Version>,
) -> Result<String, String> {
    let workspace_path = engine.join("Cargo.toml");
    let available = engine_workspace
        .get("dependencies")
        .and_then(Item::as_table)
        .ok_or_else(|| at(&workspace_path, "missing workspace.dependencies"))?;

    let template_manifest = template.join("Cargo.toml");
    let mut manifest = read_manifest(&template_manifest)?;
    let template_package = manifest
        .get("package")
        .and_then(Item::as_table)
        .ok_or_else(|| at(&template_manifest, "missing package"))?;
    let mut inherited_package = Table::new();
    for (name, settings) in template_package {
        if settings.get("workspace").and_then(Item::as_bool) == Some(true) {
            let field = package.get(name).cloned().ok_or_else(|| {
                at(
                    &workspace_path,
                    format!("missing workspace package field {name}"),
                )
            })?;
            inherited_package.insert(name, field);
        }
    }

    let mut inherited = Table::new();
    for section in ["dependencies", "build-dependencies", "dev-dependencies"] {
        let Some(dependencies) = manifest.get(section).and_then(Item::as_table) else {
            continue;
        };
        for (name, settings) in dependencies {
            if settings.get("workspace").and_then(Item::as_bool) != Some(true) {
                continue;
            }
            let mut dependency = available.get(name).cloned().ok_or_else(|| {
                at(
                    &workspace_path,
                    format!("missing workspace dependency {name}"),
                )
            })?;
            if let Some(table) = dependency.as_table_like_mut()
                && table.contains_key("path")
            {
                if let Some(version) = sdk_version {
                    table.remove("path");
                    table.insert("version", value(format!("={version}")));
                } else {
                    let path = table.get_mut("path").expect("checked above");
                    let relative = path
                        .as_str()
                        .ok_or_else(|| at(&workspace_path, format!("invalid path for {name}")))?;
                    let absolute = engine.join(relative);
                    *path =
                        value(absolute.to_str().ok_or_else(|| {
                            at(&absolute, "Cargo dependency paths must be UTF-8")
                        })?);
                }
            }
            inherited.insert(name, dependency);
        }
    }

    // Give the copy a workspace root so Cargo cannot inherit defaults from an
    // unrelated workspace that happens to enclose the destination.
    let mut workspace = Table::new();
    if let Some(resolver) = engine_workspace.get("resolver") {
        workspace.insert("resolver", resolver.clone());
    }
    workspace.insert("package", Item::Table(inherited_package));
    workspace.insert("dependencies", Item::Table(inherited));
    manifest.insert("workspace", Item::Table(workspace));
    Ok(manifest.to_string())
}

pub(crate) fn read_manifest(path: &Path) -> Result<DocumentMut, String> {
    fs::read_to_string(path)
        .map_err(|error| at(path, error))?
        .parse()
        .map_err(|error| at(path, error))
}

fn check_new_destination(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(at(path, error)),
        Ok(_) => Err(at(path, "destination already exists")),
    }
}

fn copy_entry(source: &Path, destination: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(source).map_err(|error| at(source, error))?;
    if metadata.is_dir() {
        fs::create_dir(destination).map_err(|error| at(destination, error))?;
        for entry in fs::read_dir(source).map_err(|error| at(source, error))? {
            let entry = entry.map_err(|error| at(source, error))?;
            copy_entry(&entry.path(), &destination.join(entry.file_name()))?;
        }
    } else if metadata.is_file() {
        fs::copy(source, destination).map_err(|error| {
            at(
                source,
                format!("copying to {}: {error}", destination.display()),
            )
        })?;
    } else {
        return Err(at(source, "expected a regular file or directory"));
    }
    Ok(())
}

fn write(path: &Path, contents: &str) -> Result<(), String> {
    fs::write(path, contents).map_err(|error| at(path, error))
}

fn at(path: &Path, error: impl Display) -> String {
    format!("{}: {error}", path.display())
}
