use crate::{assets::MeshAsset, gizmo::Scale};
use engine_scene::{
    Truth, TruthObject,
    project::{PlayNode, ProjectComponents, ProjectFields, ProjectValue},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus},
};

#[derive(Default, Deserialize)]
pub struct Project {
    #[serde(skip)]
    pub root: PathBuf,
    #[serde(default)]
    pub components: ProjectComponents,
    #[serde(default)]
    pub scene: Option<PathBuf>,
    #[serde(default)]
    pub play: Option<PlayLaunch>,
    #[serde(default)]
    pub tools: std::collections::BTreeMap<String, Launch>,
    #[serde(skip)]
    manifest_source: String,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Launch {
    pub executable: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename = "Launch")]
pub struct PlayLaunch {
    pub executable: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub standalone: bool,
}

impl Project {
    pub fn open(path: &Path) -> Result<Self, String> {
        let manifest = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(path, manifest)
    }

    fn parse(path: &Path, manifest: String) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Manifest {
            schema_version: u32,
            #[serde(default)]
            editor: Project,
        }
        let Manifest {
            schema_version,
            mut editor,
        } = ron::from_str(&manifest).map_err(|e| e.to_string())?;
        if schema_version != 1 {
            return Err(format!("Unsupported project version {schema_version}"));
        }
        editor.root = path.parent().ok_or("Missing project directory")?.to_owned();
        editor.manifest_source = manifest;
        for (name, fields) in &editor.components {
            if name.trim().is_empty() || fields.keys().any(|k| k.trim().is_empty()) {
                return Err("Component and field names must be nonempty".into());
            }
            if fields
                .values()
                .any(|v| matches!(v, ProjectValue::Number(n) if !n.is_finite()))
            {
                return Err(format!("Invalid default in {name}"));
            }
        }
        Ok(editor)
    }

    pub fn component(&self, index: usize) -> Result<(&String, &ProjectFields), String> {
        self.components
            .iter()
            .nth(index)
            .ok_or_else(|| "Unknown component".into())
    }

    pub fn validate(&self, components: &ProjectComponents) -> Result<(), String> {
        for (name, fields) in components {
            let schema = self
                .components
                .get(name)
                .ok_or_else(|| format!("Unregistered component {name}"))?;
            for (key, value) in fields {
                let default = schema
                    .get(key)
                    .ok_or_else(|| format!("Unknown field {name}.{key}"))?;
                if std::mem::discriminant(value) != std::mem::discriminant(default)
                    || matches!(value, ProjectValue::Number(n) if !n.is_finite())
                {
                    return Err(format!("Invalid value for {name}.{key}"));
                }
            }
        }
        Ok(())
    }

    pub fn snapshot(
        &self,
        truth: &Truth<'_>,
        assets: &crate::assets::Assets,
    ) -> Result<String, String> {
        let scene = truth
            .compile(|id, node, _| {
                let mut components = attachments(node)?;
                self.validate(&components)?;
                for (name, fields) in &mut components {
                    for (field, default) in &self.components[name] {
                        fields
                            .entry(field.clone())
                            .or_insert_with(|| default.clone());
                    }
                }
                let primitive = crate::primitive::is_primitive(truth, node)
                    .then(|| crate::primitive::compile(truth, id, node))
                    .transpose()?;
                Ok::<_, String>(PlayNode {
                    id: id.to_string(),
                    name: read(node, "name")?,
                    position: read(node, "position")?,
                    rotation: if primitive.is_none() {
                        read(node, "rotation")?
                    } else {
                        None
                    },
                    scale: if primitive.is_none() {
                        read::<Scale>(node, "scale")?.map(|s| s.0)
                    } else {
                        None
                    },
                    primitive,
                    mesh: read::<MeshAsset>(node, "mesh")?.map(|s| s.0.to_string()),
                    components,
                    systems: crate::systems::compile(node, assets)?,
                })
            })
            .map_err(|e| e.to_string())?
            .into_compiled();
        ron::to_string(&scene).map_err(|e| e.to_string())
    }

    pub fn start(&self, snapshot: impl FnOnce() -> Result<String, String>) -> Result<Play, String> {
        let launch = self
            .play
            .as_ref()
            .ok_or("Open a project with a Play executable")?;
        let directory = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut executable = self.root.join(&launch.executable);
        if cfg!(windows) && executable.extension().is_none() {
            executable.set_extension("exe");
        }
        let mut cmd = Command::new(&executable);
        cmd.args(&launch.args).current_dir(&self.root);
        if !launch.standalone {
            let path = directory.path().join("play.ron");
            fs::write(&path, snapshot()?).map_err(|e| e.to_string())?;
            cmd.arg(path);
        }
        Play::launch(cmd, directory, "Play")
    }

    pub fn tool(
        &self,
        name: &'static str,
        snapshot: impl FnOnce() -> Result<String, String>,
    ) -> Result<Play, String> {
        self.run_tool(name, None, snapshot)
    }

    pub fn package(&self, output: &Path) -> Result<Play, String> {
        self.run_tool("package", Some(output), || {
            Err("Package a project using its saved files".into())
        })
    }

    fn run_tool(
        &self,
        name: &'static str,
        output: Option<&Path>,
        snapshot: impl FnOnce() -> Result<String, String>,
    ) -> Result<Play, String> {
        let launch = self
            .tools
            .get(name)
            .ok_or_else(|| format!("Configure editor.tools[{name:?}] in project.ron"))?;
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let path = dir.path().join("play.ron");
        if launch.args.iter().any(|a| a == "{snapshot}") {
            fs::write(&path, snapshot()?).map_err(|e| e.to_string())?;
        }
        let exe = if launch.executable == Path::new("{sdk-cli}") {
            engine_cli::sdk::resolve_project(&self.root)
                .map_err(|error| error.to_string())?
                .ok_or("The SDK tool requires an SDK-bound project")?
                .tool("engine-cli")
        } else if launch.executable.components().count() == 1 {
            launch.executable.clone()
        } else {
            self.root.join(&launch.executable)
        };
        let mut cmd = Command::new(exe);
        cmd.current_dir(&self.root);
        for arg in &launch.args {
            match arg.as_str() {
                "{snapshot}" => cmd.arg(&path),
                "{output}" => cmd.arg(output.ok_or("Choose a package destination directory")?),
                _ => cmd.arg(arg),
            };
        }
        Play::launch(cmd, dir, name)
    }
}

pub(crate) fn read<T: DeserializeOwned + 'static>(
    node: &TruthObject,
    key: &str,
) -> Result<Option<T>, String> {
    node.property(key)
        .map(|v| v.read())
        .transpose()
        .map_err(|e| e.to_string())
}

pub fn attachments(node: &TruthObject) -> Result<ProjectComponents, String> {
    Ok(read(node, "components")?.unwrap_or_default())
}

pub fn display(value: &ProjectValue) -> String {
    match value {
        ProjectValue::Text(text) => text.clone(),
        ProjectValue::Number(n) => n.to_string(),
        ProjectValue::Bool(b) => b.to_string(),
    }
}

pub fn parse(default: &ProjectValue, input: &str) -> Result<ProjectValue, String> {
    Ok(match default {
        ProjectValue::Text(_) => ProjectValue::Text(input.into()),
        ProjectValue::Number(_) => ProjectValue::Number(
            input
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or("Enter a finite number")?,
        ),
        ProjectValue::Bool(_) => {
            ProjectValue::Bool(input.trim().parse().map_err(|_| "Enter true or false")?)
        }
    })
}

pub struct Play {
    child: Child,
    _directory: tempfile::TempDir,
    log: fs::File,
    pub label: &'static str,
}

impl Play {
    pub fn launch(
        mut cmd: Command,
        directory: tempfile::TempDir,
        label: &'static str,
    ) -> Result<Self, String> {
        let path = directory.path().join("output.log");
        let output = fs::OpenOptions::new()
            .create_new(true)
            .append(true)
            .open(&path)
            .map_err(|e| e.to_string())?;
        let err = output.try_clone().map_err(|e| e.to_string())?;
        let log = fs::File::open(path).map_err(|e| e.to_string())?;
        let child = cmd
            .stdout(output)
            .stderr(err)
            .spawn()
            .map_err(|e| format!("{label} ({}): {e}", cmd.get_program().to_string_lossy()))?;
        Ok(Self {
            child,
            _directory: directory,
            log,
            label,
        })
    }

    pub fn output(&mut self) -> std::io::Result<String> {
        use std::io::{Read, Seek, SeekFrom};
        let end = self.log.metadata()?.len();
        let pos = self.log.stream_position()?;
        if end.saturating_sub(pos) > 16384 {
            self.log.seek(SeekFrom::Start(end - 16384))?;
        }
        let mut bytes = Vec::new();
        (&mut self.log).take(16384).read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn reload(&self, snapshot: &str) -> Result<(), String> {
        use std::io::Write;
        let mut pending =
            tempfile::NamedTempFile::new_in(self._directory.path()).map_err(|e| e.to_string())?;
        pending
            .write_all(snapshot.as_bytes())
            .map_err(|e| e.to_string())?;
        pending
            .persist(self._directory.path().join("reload.ron"))
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn status(&mut self) -> std::io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }
}

impl Drop for Play {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

mod settings;
#[cfg(test)]
mod tests;
pub use settings::Setting;
