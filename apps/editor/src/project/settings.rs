use super::*;
use ron::value::RawValue;
use std::io::Write;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Scene,
    Executable,
    Arguments,
}

impl Setting {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Scene, "Initial scene"),
        (Self::Executable, "Play executable"),
        (Self::Arguments, "Play arguments"),
    ];
}

impl Project {
    pub fn setting(&self, field: Setting) -> String {
        match field {
            Setting::Scene => self
                .scene
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            Setting::Executable => self
                .play
                .as_ref()
                .map(|p| p.executable.display().to_string())
                .unwrap_or_default(),
            Setting::Arguments => ron::to_string(
                &self
                    .play
                    .as_ref()
                    .map(|p| p.args.as_slice())
                    .unwrap_or_default(),
            )
            .unwrap(),
        }
    }

    pub fn save_setting(&mut self, field: Setting, value: &str) -> Result<(), String> {
        let path = self.root.join("project.ron");
        let original = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        if original != self.manifest_source {
            return Err(
                "Manifest changed on disk. Reopen the project before editing settings.".into(),
            );
        }
        let mut scene = self.scene.clone();
        let mut play = self.play.clone();
        match field {
            Setting::Scene => {
                scene = (!value.trim().is_empty()).then(|| PathBuf::from(value));
            }
            Setting::Executable if value.trim().is_empty() => play = None,
            Setting::Executable => {
                play.get_or_insert_with(Default::default).executable = value.into()
            }
            Setting::Arguments => {
                play.as_mut().ok_or("Set a Play executable first")?.args = ron::from_str(value)
                    .map_err(|e| format!("Expected a list of quoted arguments: {e}"))?
            }
        }
        let (key, new_value) = match field {
            Setting::Scene => ("scene", ron::to_string(&scene)),
            _ => ("play", ron::to_string(&play)),
        };
        let updated = replace_setting(
            &original,
            key,
            &new_value.map_err(|e| e.to_string())?,
            field,
            play.as_ref(),
        )?;
        let project = Self::parse(&path, updated)?;
        let mut pending = tempfile::NamedTempFile::new_in(&self.root).map_err(|e| e.to_string())?;
        pending
            .write_all(project.manifest_source.as_bytes())
            .and_then(|_| pending.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        pending.persist(path).map_err(|e| e.to_string())?;
        *self = project;
        Ok(())
    }
}

// Borrow field spans from the parser to retain comments, project extensions and enum payloads.
#[derive(Default)]
struct Span<'a>(Option<&'a RawValue>);
impl<'de: 'a, 'a> Deserialize<'de> for Span<'a> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        <&RawValue>::deserialize(d).map(|raw| Span(Some(raw)))
    }
}
fn replace_setting(
    original: &str,
    key: &str,
    value: &str,
    setting: Setting,
    launch: Option<&PlayLaunch>,
) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Manifest<'a> {
        #[serde(borrow)]
        schema_version: &'a RawValue,
        #[serde(default, borrow)]
        editor: Span<'a>,
    }
    #[derive(Deserialize)]
    #[serde(rename = "Project")]
    struct Editor<'a> {
        #[serde(default, borrow)]
        scene: Span<'a>,
        #[serde(default, borrow)]
        play: Span<'a>,
    }
    #[derive(Deserialize)]
    #[serde(rename = "Launch")]
    struct LaunchFields<'a> {
        #[serde(borrow)]
        executable: &'a RawValue,
        #[serde(default, borrow)]
        args: Span<'a>,
    }
    let m: Manifest = ron::from_str(original).map_err(|e| e.to_string())?;
    let offset = |slice: &str| slice.as_ptr() as usize - original.as_ptr() as usize;
    let mut out = original.to_owned();
    if let Some(raw) = m.editor.0 {
        let editor: Editor = raw.into_rust().map_err(|e| e.to_string())?;
        let field = if key == "scene" {
            editor.scene
        } else {
            editor.play
        };
        if let Some(old) = field.0 {
            if key == "play"
                && let Some(launch) = launch
                && let Some(fields) = old
                    .into_rust::<Option<LaunchFields>>()
                    .map_err(|e| e.to_string())?
            {
                let (target, encoded) = match setting {
                    Setting::Executable => {
                        (Some(fields.executable), ron::to_string(&launch.executable))
                    }
                    Setting::Arguments => (fields.args.0, ron::to_string(&launch.args)),
                    Setting::Scene => unreachable!(),
                };
                let encoded = encoded.map_err(|e| e.to_string())?;
                if let Some(raw) = target {
                    let raw = raw.trim().get_ron();
                    out.replace_range(offset(raw)..offset(raw) + raw.len(), &encoded);
                } else {
                    let exe = fields.executable.trim().get_ron();
                    out.insert_str(offset(exe) + exe.len(), &format!(", args: {encoded}"));
                }
                return Ok(out);
            }
            let old = old.trim().get_ron();
            out.replace_range(offset(old)..offset(old) + old.len(), value);
        } else {
            let text = raw.trim().get_ron();
            let open = text.find('(').ok_or("Expected an editor settings struct")?;
            out.insert_str(offset(text) + open + 1, &format!("{key}: {value}, "));
        }
    } else {
        let version = m.schema_version.trim().get_ron();
        out.insert_str(
            offset(version) + version.len(),
            &format!(", editor: ({key}: {value})"),
        );
    }
    Ok(out)
}
