//! Installed SDK discovery, version selection and Cargo configuration.

use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
};

use semver::Version;
use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, InlineTable, Item, Table, Value};

use crate::new_project::{create, read_manifest, workspace_version};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Installations = BTreeMap<String, PathBuf>;

const MARKER: &str = "sdk.ron";
const REGISTRY: &str = "sdks.ron";

#[derive(Deserialize, Serialize)]
struct Manifest {
    version: String,
    revision: String,
    host: String,
}

pub struct Sdk {
    root: PathBuf,
    pub version: Version,
}

impl Sdk {
    /// An absent marker identifies a source checkout or a standalone tool.
    pub fn at(root: &Path) -> Result<Option<Self>> {
        let path = root.join(MARKER);
        let manifest: Manifest = match fs::read_to_string(&path) {
            Ok(text) => ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("{}: {e}", path.display()).into()),
        };
        let expected_host = host();
        if manifest.host != expected_host {
            return Err(format!(
                "{} is for {}, this host is {expected_host}",
                path.display(),
                manifest.host
            )
            .into());
        }
        let sdk = Self::from_workspace(root)?;
        let version = Version::parse(&manifest.version)?;
        if sdk.version != version {
            return Err(format!(
                "{} declares SDK {version}, but its bundled workspace is {}",
                path.display(),
                sdk.version
            )
            .into());
        }
        Ok(Some(sdk))
    }

    fn from_workspace(root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let version = workspace_version(&read_manifest(&root.join("Cargo.toml"))?)?;
        Ok(Self { root, version })
    }

    pub fn beside_executable() -> Result<Option<Self>> {
        let executable = env::current_exe()?;
        let Some(bin) = executable.parent().filter(|p| p.ends_with("bin")) else {
            return Ok(None);
        };
        Self::at(bin.parent().ok_or("SDK bin has no parent directory")?)
    }

    pub fn tool(&self, name: &str) -> PathBuf {
        self.root
            .join("bin")
            .join(format!("{name}{}", env::consts::EXE_SUFFIX))
    }

    pub fn verify_tools(&self) -> Result<()> {
        for name in ["engine-launcher", "engine-editor", "engine-cli"] {
            let tool = self.tool(name);
            let output = Command::new(&tool)
                .args(["--version", "--format=plain"])
                .output()
                .map_err(|e| format!("checking SDK tool {}: {e}", tool.display()))?;
            let expected = format!("{name} {}", self.version);
            if !output.status.success() || std::str::from_utf8(&output.stdout)?.trim() != expected {
                return Err(format!(
                    "{}: expected {expected}, got {} ({})",
                    tool.display(),
                    String::from_utf8_lossy(&output.stdout).trim(),
                    output.status
                )
                .into());
            }
        }
        Ok(())
    }

    pub fn create_project(&self, template: &str, destination: &Path) -> Result<PathBuf> {
        self.verify_tools()?;
        let lock = self
            .root
            .join("templates")
            .join(template)
            .join("Cargo.lock");
        Ok(create(
            &self.root,
            template,
            destination,
            Some((&self.version, &lock)),
        )?)
    }

    /// Keep the returned file alive while Cargo runs. The patch paths never
    /// enter the project's manifest, lockfile or working tree.
    fn cargo_config(&self, project: &Path) -> Result<tempfile::NamedTempFile> {
        let workspace = read_manifest(&self.root.join("Cargo.toml"))?;
        let dependencies = workspace
            .get("workspace")
            .and_then(|workspace| workspace.get("dependencies"))
            .and_then(Item::as_table)
            .ok_or("missing SDK workspace dependencies")?;
        let project = read_manifest(&project.join("Cargo.toml"))?;
        let inherited = project
            .get("workspace")
            .and_then(|workspace| workspace.get("dependencies"))
            .and_then(Item::as_table);
        let mut patches = Table::new();
        for (name, dependency) in dependencies {
            let Some(relative) = dependency.get("path").and_then(Item::as_str) else {
                continue;
            };
            let referenced = inherited.is_some_and(|table| table.contains_key(name))
                || ["dependencies", "build-dependencies", "dev-dependencies"]
                    .iter()
                    .any(|section| {
                        project
                            .get(section)
                            .is_some_and(|table| table.get(name).is_some())
                    });
            if referenced {
                let path = self.root.join(relative);
                let mut entry = InlineTable::new();
                entry.insert(
                    "path",
                    Value::from(
                        path.to_str()
                            .ok_or_else(|| format!("SDK path must be UTF-8: {}", path.display()))?,
                    ),
                );
                patches.insert(name, Item::Value(Value::InlineTable(entry)));
            }
        }
        let mut config = DocumentMut::new();
        config["patch"]["crates-io"] = Item::Table(patches);
        let mut file = tempfile::Builder::new().suffix(".toml").tempfile()?;
        file.write_all(config.to_string().as_bytes())?;
        Ok(file)
    }

    pub fn require_version(&self, requested: &Version) -> Result<()> {
        if &self.version != requested {
            return Err(format!(
                "project requires SDK {requested}, but {} contains SDK {}",
                self.root.display(),
                self.version
            )
            .into());
        }
        Ok(())
    }

    pub fn remember(&self, state: &Path) -> Result<()> {
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(state.join("projects.lock"))?;
        lock.lock()?;
        let mut installations = read_installations(state)?;
        if installations.get(&self.version.to_string()) != Some(&self.root) {
            installations.insert(self.version.to_string(), self.root.clone());
            let mut staged = tempfile::NamedTempFile::new_in(state)?;
            staged.write_all(ron::to_string(&installations)?.as_bytes())?;
            staged.persist(state.join(REGISTRY))?;
        }
        Ok(())
    }

    pub fn resolve(state: &Path, version: &Version, adjacent: Option<Self>) -> Result<Self> {
        let installations = read_installations(state)?;
        if let Some(root) = installations.get(&version.to_string()) {
            match Self::at(root) {
                Ok(Some(sdk)) if sdk.version == *version => return Ok(sdk),
                Ok(Some(sdk)) => sdk.require_version(version)?,
                Ok(None) if adjacent.as_ref().is_some_and(|sdk| sdk.version == *version) => {}
                Ok(None) => {
                    return Err(format!(
                        "SDK {version} has moved from {}. Use select-sdk to locate its new directory.",
                        root.display()
                    )
                    .into());
                }
                Err(e) => return Err(e),
            }
        }
        if let Some(sdk) = adjacent {
            sdk.require_version(version)?;
            return Ok(sdk);
        }
        Err(format!("SDK {version} was not found. Use select-sdk to locate it.").into())
    }
}

fn read_installations(state: &Path) -> Result<Installations> {
    let path = state.join(REGISTRY);
    match fs::read_to_string(&path) {
        Ok(text) => Ok(ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Installations::new()),
        Err(e) => Err(format!("{}: {e}", path.display()).into()),
    }
}

pub fn project_version(project: &Path) -> Result<Option<Version>> {
    #[derive(Deserialize)]
    struct Project {
        #[serde(default)]
        sdk: bool,
        #[serde(default)]
        engine_version: String,
    }
    let path = project.join("project.ron");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display()).into()),
    };
    let project: Project = ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if project.sdk {
        Ok(Some(Version::parse(&project.engine_version).map_err(
            |e| {
                format!(
                    "{}: invalid SDK version {:?}: {e}",
                    path.display(),
                    project.engine_version
                )
            },
        )?))
    } else {
        Ok(None)
    }
}

fn cargo() -> Command {
    Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
}

pub fn resolve_project(project: &Path) -> Result<Option<Sdk>> {
    project_version(project)?
        .map(|version| {
            let sdk = Sdk::resolve(
                &crate::projects::state_dir()?,
                &version,
                Sdk::beside_executable()?,
            )?;
            sdk.verify_tools()?;
            Ok(sdk)
        })
        .transpose()
}

pub fn cargo_for_project(project: &Path) -> Result<(Command, Option<tempfile::NamedTempFile>)> {
    let mut cargo = cargo();
    let config = resolve_project(project)?
        .map(|sdk| sdk.cargo_config(project))
        .transpose()?;
    if let Some(config) = &config {
        if !project.join("Cargo.lock").is_file() {
            return Err(format!("SDK project {} is missing Cargo.lock", project.display()).into());
        }
        cargo.arg("--config").arg(config.path());
    }
    Ok((cargo, config))
}

fn host() -> String {
    format!("{}-{}", env::consts::OS, env::consts::ARCH)
}

/// Complete an unpacked SDK staging directory using the matching built tools.
/// Resolve each code template from the workspace lock before writing the marker.
pub fn prepare(root: &Path, revision: &str) -> Result<()> {
    if revision.len() != 40 || !revision.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("expected the full Git source revision".into());
    }
    let sdk = Sdk::from_workspace(root)?;
    if sdk.root.join(MARKER).try_exists()? {
        return Err(format!("{} is already an installed SDK", sdk.root.display()).into());
    }
    sdk.verify_tools()?;
    let scratch = tempfile::tempdir()?;
    for (template, _) in crate::PROJECT_TEMPLATES {
        let source = sdk.root.join("templates").join(template);
        let project = create(
            &sdk.root,
            template,
            &scratch.path().join(template),
            Some((&sdk.version, &sdk.root.join("Cargo.lock"))),
        )?;
        if !project.join("Cargo.toml").is_file() {
            continue;
        }
        let config = sdk.cargo_config(&project)?;
        let status = cargo()
            .current_dir(&project)
            .arg("--config")
            .arg(config.path())
            .args(["tree", "--quiet", "--prefix", "none"])
            .stdout(std::process::Stdio::null())
            .status()?;
        if !status.success() {
            return Err(
                format!("resolving the {template} template lockfile failed ({status})").into(),
            );
        }
        let mut lock = tempfile::NamedTempFile::new_in(&source)?;
        io::copy(&mut fs::File::open(project.join("Cargo.lock"))?, &mut lock)?;
        lock.persist(source.join("Cargo.lock"))?;
    }
    let mut marker = tempfile::NamedTempFile::new_in(&sdk.root)?;
    marker.write_all(
        ron::ser::to_string_pretty(
            &Manifest {
                version: sdk.version.to_string(),
                revision: revision.into(),
                host: host(),
            },
            ron::ser::PrettyConfig::default(),
        )?
        .as_bytes(),
    )?;
    marker.persist_noclobber(sdk.root.join(MARKER))?;
    Ok(())
}
