use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};

use engine_asset::{AssetGuid, AssetIndex, ImportCache, SourceAsset, gltf_prop};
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

    pub fn import_mesh(
        &self,
        guid: AssetGuid,
        cache: &ImportCache,
    ) -> std::io::Result<gltf_prop::Prop> {
        let (path, source) = self.mesh(guid)?;
        gltf_prop::Prop::load(&gltf_prop::import(&path, cache, &source.importer_settings)?)
    }
}
