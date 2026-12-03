use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};

use engine_asset::{AssetGuid, AssetIndex, SourceAsset};
use engine_core::reflection::Field;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(transparent)]
pub(crate) struct MeshAsset(pub AssetGuid);

pub(crate) fn mesh_field(field: &Field) -> bool {
    field.type_id == std::any::TypeId::of::<MeshAsset>()
}

fn is_mesh(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gltf") || ext.eq_ignore_ascii_case("glb"))
}

#[derive(Default)]
pub(crate) struct Assets {
    root: PathBuf,
    index: Option<AssetIndex>,
    pub error: Option<String>,
    pub revision: u64,
}

impl Assets {
    pub fn refresh(&mut self, scene: Option<&Path>) {
        self.root = scene
            .and_then(Path::parent)
            .unwrap_or_else(|| Path::new("."))
            .join("assets");
        self.revision += 1;
        self.error = None;
        self.index = match self
            .root
            .try_exists()
            .and_then(|exists| exists.then(|| AssetIndex::scan(&self.root)).transpose())
        {
            Ok(index) => index,
            Err(error) => {
                self.error = Some(format!("{}: {error}", self.root.display()));
                None
            }
        };
    }

    pub fn entries(&self, meshes_only: bool) -> Vec<(AssetGuid, &SourceAsset)> {
        let mut entries: Vec<_> = self
            .index
            .iter()
            .flat_map(AssetIndex::iter)
            .filter(|(_, asset)| !meshes_only || is_mesh(&asset.path))
            .collect();
        entries.sort_unstable_by(|(_, a), (_, b)| a.path.cmp(&b.path));
        entries
    }

    pub fn source(&self, guid: AssetGuid) -> Option<&SourceAsset> {
        self.index.as_ref()?.get(guid)
    }

    pub fn path(&self, guid: AssetGuid) -> Result<PathBuf, String> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        let asset = self
            .source(guid)
            .ok_or_else(|| format!("Missing asset {guid}"))?;
        Ok(self.root.join(&asset.path))
    }

    pub fn wav(&self, guid: AssetGuid) -> Result<PathBuf, String> {
        let path = self.path(guid)?;
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        {
            return Err(format!("Expected a WAV clip, found {}", path.display()));
        }
        path.canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn cook(&self, project: &Path) -> Result<usize, String> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        let cache = engine_asset::ImportCache::new(project.join(".rgine/cooked"));
        let entries = self.entries(true);
        for (_, asset) in &entries {
            let path = self.root.join(&asset.path);
            engine_asset::gltf_prop::import(&path, &cache, &asset.importer_settings)
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(entries.len())
    }

    pub fn mesh(&self, guid: AssetGuid) -> std::io::Result<(PathBuf, &SourceAsset)> {
        if let Some(error) = &self.error {
            return Err(std::io::Error::other(error.as_str()));
        }
        let source = self
            .source(guid)
            .ok_or_else(|| std::io::Error::new(ErrorKind::NotFound, "asset GUID is missing"))?;
        if !is_mesh(&source.path) {
            return Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "expected a .gltf or .glb asset",
            ));
        }
        Ok((self.root.join(&source.path), source))
    }
}

pub fn audition(path: &Path) -> Result<crate::project::Play, String> {
    use std::process::Command;
    #[cfg(windows)]
    let cmd = {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("powershell.exe");
        // Passing the open file also supports verbatim Windows paths which SoundPlayer
        // otherwise attempts to interpret as a URI.
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        cmd.creation_flags(0x08000000).stdin(file).args([
            "-NoProfile", "-NonInteractive", "-Command",
            "$ErrorActionPreference = 'Stop'; $player = [System.Media.SoundPlayer]::new([Console]::OpenStandardInput()); $player.Load(); $player.PlaySync()",
        ]);
        cmd
    };
    #[cfg(not(windows))]
    let cmd = {
        let mut cmd = Command::new(if cfg!(target_os = "macos") {
            "afplay"
        } else {
            "aplay"
        });
        cmd.arg(path).stdin(std::process::Stdio::null());
        cmd
    };
    crate::project::Play::launch(
        cmd,
        tempfile::tempdir().map_err(|e| e.to_string())?,
        "Audition",
    )
}
