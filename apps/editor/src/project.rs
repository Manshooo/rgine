use crate::{assets::MeshAsset, gizmo::Scale};
use engine_scene::{
    Truth, TruthObject,
    project::{ProjectComponents, ProjectFields, ProjectNode, ProjectValue},
};
use serde::{Deserialize, de::DeserializeOwned};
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
    pub play: Option<Launch>,
}

#[derive(Deserialize)]
pub struct Launch {
    executable: PathBuf,
    #[serde(default)]
    args: Vec<String>,
}

impl Project {
    pub fn open(path: &Path) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Manifest {
            schema_version: u32,
            #[serde(default)]
            editor: Project,
        }
        let manifest = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let Manifest {
            schema_version,
            mut editor,
        } = ron::from_str(&manifest).map_err(|e| e.to_string())?;
        if schema_version != 1 {
            return Err(format!("Unsupported project version {schema_version}"));
        }
        editor.root = path.parent().ok_or("Missing project directory")?.to_owned();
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

    pub fn snapshot(&self, truth: &Truth<'_>) -> Result<String, String> {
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
                Ok::<_, String>(ProjectNode {
                    id: id.to_string(),
                    name: read(node, "name")?,
                    position: read(node, "position")?,
                    rotation: read(node, "rotation")?,
                    scale: read::<Scale>(node, "scale")?.map(|s| s.0),
                    mesh: read::<MeshAsset>(node, "mesh")?.map(|s| s.0.to_string()),
                    components,
                })
            })
            .map_err(|e| e.to_string())?
            .into_compiled();
        ron::to_string(&scene).map_err(|e| e.to_string())
    }

    pub fn start(&self, truth: &Truth<'_>) -> Result<Play, String> {
        let launch = self
            .play
            .as_ref()
            .ok_or("Open a project with a Play executable")?;
        let directory = tempfile::tempdir().map_err(|e| e.to_string())?;
        let path = directory.path().join("play.ron");
        fs::write(&path, self.snapshot(truth)?).map_err(|e| e.to_string())?;
        let mut executable = self.root.join(&launch.executable);
        if cfg!(windows) && executable.extension().is_none() {
            executable.set_extension("exe");
        }
        let child = Command::new(&executable)
            .args(&launch.args)
            .arg(path)
            .current_dir(&self.root)
            .spawn()
            .map_err(|e| format!("{}: {e}", executable.display()))?;
        Ok(Play {
            child,
            _directory: directory,
        })
    }
}

fn read<T: DeserializeOwned + 'static>(node: &TruthObject, key: &str) -> Result<Option<T>, String> {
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
}

impl Play {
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

#[cfg(test)]
mod tests;
