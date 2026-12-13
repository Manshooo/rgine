use std::{
    collections::{BTreeMap, btree_map::Entry},
    fmt, io,
    path::{Path, PathBuf},
};

use engine_core::TypeRegistry;
use uuid::Uuid;

use super::{ObjectId, PrefabInstance, Truth};
use crate::SourceFiles;

/// One resolved authoring candidate. Its origins never enter the cooked scene.
#[derive(Debug)]
pub struct ResolvedScene<'registry> {
    truth: Truth<'registry>,
    root: PathBuf,
    paths: BTreeMap<Uuid, PathBuf>,
    placements: BTreeMap<ObjectId, PrefabInstance>,
    nodes: BTreeMap<ObjectId, (ObjectId, ObjectId)>,
}

/// The file to edit and both sides of a resolved object identity.
#[derive(Debug, PartialEq, Eq)]
pub struct SceneOrigin<'a> {
    pub path: &'a Path,
    pub source_node: ObjectId,
    pub placement: Option<ObjectId>,
    pub resolved: ObjectId,
}

impl fmt::Display for SceneOrigin<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: node {}", self.path.display(), self.source_node)?;
        if let Some(instance) = self.placement {
            write!(f, ", placement {instance}, resolved {}", self.resolved)?;
        }
        Ok(())
    }
}

impl<'registry> ResolvedScene<'registry> {
    pub fn truth(&self) -> &Truth<'registry> {
        &self.truth
    }

    /// Pass the offending field for override-aware diagnostics, or None for the
    /// defining node. Removed and unknown objects have no origin in this candidate.
    pub fn origin(&self, resolved: ObjectId, field: Option<&str>) -> Option<SceneOrigin<'_>> {
        self.truth.object(resolved)?;
        let Some(&(placement, source_node)) = self.nodes.get(&resolved) else {
            return Some(SceneOrigin {
                path: &self.root,
                source_node: resolved,
                placement: None,
                resolved,
            });
        };
        let link = &self.placements[&placement];
        let local = field.is_some_and(|name| {
            link.overrides
                .get(&source_node)
                .is_some_and(|fields| fields.0.contains_key(name))
        });
        Some(SceneOrigin {
            path: if local {
                &self.root
            } else {
                &self.paths[&link.asset]
            },
            source_node,
            placement: Some(placement),
            resolved,
        })
    }
}

/// Read a root and only the linked sources it uses, once per GUID and path.
/// Supply fresh inputs for each attempt. File-backed lookups must read their
/// index via the supplied tracker, including when the mapping is missing.
/// Paths returned by the lookup are used as-is.
pub fn load_scene<'registry>(
    registry: &'registry TypeRegistry,
    root: impl AsRef<Path>,
    inputs: &mut SourceFiles,
    mut lookup: impl FnMut(Uuid, &mut SourceFiles) -> io::Result<Option<PathBuf>>,
) -> io::Result<ResolvedScene<'registry>> {
    let root = root.as_ref();
    let scene = read(registry, inputs, root)?;
    let mut resolved = ResolvedScene {
        truth: scene.snapshot(),
        root: root.to_owned(),
        paths: BTreeMap::new(),
        placements: BTreeMap::new(),
        nodes: BTreeMap::new(),
    };
    let mut sources = BTreeMap::new();
    for (id, placement) in scene.placements() {
        let link = scene.prefab(id).map_err(|error| at(root, error))?;
        let context = |error: io::Error| {
            io::Error::new(
                error.kind(),
                format!(
                    "{}: placement {id}, asset {}: {error}",
                    root.display(),
                    link.asset
                ),
            )
        };
        let path = match resolved.paths.entry(link.asset) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let path = lookup(link.asset, inputs)
                    .map_err(context)?
                    .ok_or_else(|| {
                        context(io::Error::new(
                            io::ErrorKind::NotFound,
                            "unmapped prefab GUID",
                        ))
                    })?;
                entry.insert(path)
            }
        };
        let source = match sources.entry(path.clone()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(read(registry, inputs, path).map_err(context)?),
        };
        let remap = resolved
            .truth
            .expand_prefab(id, placement, &link, source)
            .map_err(|error| context(at(path, error)))?;
        for (node, object) in remap {
            resolved.nodes.insert(object, (id, node));
        }
        resolved.placements.insert(id, link);
    }
    Ok(resolved)
}

fn read<'r>(
    registry: &'r TypeRegistry,
    inputs: &mut SourceFiles,
    path: &Path,
) -> io::Result<Truth<'r>> {
    let bytes = inputs
        .read(path)
        .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))?;
    let text = std::str::from_utf8(&bytes).map_err(|error| at(path, error))?;
    Truth::from_ron(registry, text).map_err(|error| at(path, error))
}

fn at(path: &Path, error: impl fmt::Display) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{}: {error}", path.display()),
    )
}
