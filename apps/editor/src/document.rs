mod prefabs;

use std::{
    any::TypeId,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use engine_core::{
    Reflect, TypeRegistry,
    reflection::{Field, TypeRegistration, TypeShape},
};
use engine_scene::{ObjectId, SceneTypeName, Truth, TruthError};

use crate::{
    assets::{Assets, MeshAsset},
    gizmo::{Mode, Scale},
    inspector::{field_editor, register_fields, register_ron},
};

#[allow(dead_code)]
#[derive(Reflect)]
#[reflect(display_name = "Level node")]
struct LevelNode {
    #[reflect(display_name = "Name", tooltip = "Name shown in the hierarchy.")]
    name: String,
    #[reflect(
        display_name = "Position",
        tooltip = "World-space coordinates as (x, y, z)."
    )]
    position: [f32; 3],
    #[reflect(display_name = "Mesh", tooltip = "Static glTF asset from the project.")]
    mesh: MeshAsset,
    #[reflect(display_name = "Rotation", tooltip = "Euler X, Y, Z in degrees.")]
    rotation: [f32; 3],
    #[reflect(display_name = "Scale", tooltip = "Positive X, Y, Z scale factors.")]
    scale: Scale,
    components: engine_scene::project::ProjectComponents,
    #[reflect(display_name = "Camera lens")]
    camera: engine_scene::project::CameraSettings,
    #[reflect(display_name = "Directional light")]
    light: engine_scene::project::LightSettings,
    #[reflect(display_name = "PBR material")]
    material: engine_scene::project::MaterialSettings,
    #[reflect(display_name = "Rigid body")]
    body: engine_scene::project::Body,
    #[reflect(display_name = "Box collider")]
    collider: engine_scene::project::BoxCollider,
    #[reflect(display_name = "Layout XML")]
    layout: String,
    #[reflect(display_name = "Stylesheet CSS")]
    style: String,
    #[reflect(display_name = "Action key")]
    input: String,
    audio: crate::systems::AudioClip,
}

pub fn registry() -> TypeRegistry {
    let mut registry = TypeRegistry::default();
    registry
        .register_reflect::<LevelNode>()
        .insert_metadata(SceneTypeName("rgine.level_node"));
    register_fields(&mut registry);
    engine_scene::register_prefabs(&mut registry);
    engine_scene::register_primitives(&mut registry);
    register_ron::<[f32; 4]>(&mut registry, |values| {
        values
            .iter()
            .all(|v| v.is_finite())
            .then_some(())
            .ok_or("Enter four finite numbers.")
    });
    crate::systems::register(&mut registry);
    register_ron::<MeshAsset>(&mut registry, |_| Ok(()));
    register_ron::<Scale>(&mut registry, |scale| {
        scale
            .0
            .iter()
            .all(|value| value.is_finite() && *value > 0.0)
            .then_some(())
            .ok_or("Enter positive, finite scale factors.")
    });
    registry
}

pub struct Row {
    pub id: ObjectId,
    pub depth: usize,
}

pub struct Document<'registry> {
    truth: Truth<'registry>,
    path: Option<PathBuf>,
    saved_at: Option<usize>,
    revision: u64,
    pub selected: Option<ObjectId>,
    pub assets: Assets,
    pub project: crate::project::Project,
}

impl<'registry> Document<'registry> {
    pub fn new(registry: &'registry TypeRegistry) -> Self {
        Self {
            truth: Truth::new(registry),
            path: None,
            saved_at: Some(0),
            revision: 0,
            selected: None,
            assets: Assets::default(),
            project: Default::default(),
        }
    }

    pub fn reset(&mut self) {
        *self = Self {
            revision: self.revision + 1,
            project: std::mem::take(&mut self.project),
            assets: std::mem::take(&mut self.assets),
            ..Self::new(self.truth.registry())
        };
        self.refresh_assets();
    }

    pub fn truth(&self) -> &Truth<'registry> {
        &self.truth
    }

    pub fn registration(&self, id: ObjectId) -> Option<&'registry TypeRegistration> {
        self.truth
            .registry()
            .get_by_key(self.truth.object(id)?.type_key())
    }

    pub fn fields(&self, id: ObjectId) -> &'registry [Field] {
        match self
            .registration(id)
            .and_then(TypeRegistration::schema)
            .map(|schema| &schema.shape)
        {
            Some(TypeShape::Struct(fields)) => fields,
            _ => &[],
        }
    }

    pub fn can_rename(&self, id: ObjectId) -> bool {
        self.fields(id).iter().any(is_name_field)
    }

    pub fn can_transform(&self, id: ObjectId, mode: Mode) -> bool {
        self.fields(id)
            .iter()
            .any(|field| field.name == mode.field() && field.type_id == mode.field_type())
    }

    pub fn edit_field(&mut self, id: ObjectId, name: &str, input: &str) -> Result<(), String> {
        let field = self
            .fields(id)
            .iter()
            .find(|field| field.name == name)
            .ok_or_else(|| format!("The selected object has no field {name}."))?;
        if is_name_field(field) {
            return self.rename(id, input);
        }
        let editor = field_editor(self.truth.registry(), field)
            .ok_or_else(|| format!("No editor is registered for {}.", field.type_name))?;
        let before = self.truth.journal().len();
        if (crate::systems::Section::default_input(name).is_some() || name == "collider_sensor")
            && input.is_empty()
        {
            self.truth
                .clear_property(id, name)
                .map_err(|e| e.to_string())?;
        } else {
            crate::systems::validate_text(name, input)?;
            (editor.edit)(&mut self.truth, id, field, input)?;
        }
        self.finish_edit(before);
        Ok(())
    }

    pub fn component_values(
        &self,
        id: ObjectId,
    ) -> Result<engine_scene::project::ProjectComponents, String> {
        crate::project::attachments(self.truth.object(id).ok_or("Missing node")?)
    }

    pub fn update_component(
        &mut self,
        id: ObjectId,
        index: usize,
        edit: Option<(usize, &str)>,
    ) -> Result<(), String> {
        let (name, schema) = self.project.component(index)?;
        let mut values = self.component_values(id)?;
        if let Some((index, input)) = edit {
            let (key, default) = schema.iter().nth(index).ok_or("Unknown field")?;
            values
                .get_mut(name)
                .ok_or("Component is absent")?
                .insert(key.clone(), crate::project::parse(default, input)?);
        } else {
            values.entry(name.clone()).or_insert_with(|| schema.clone());
        }
        let before = self.truth.journal().len();
        self.truth
            .set_property(id, "components", &values)
            .map_err(|e| e.to_string())?;
        self.finish_edit(before);
        Ok(())
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn history(&mut self, redo: bool) {
        let changed = if redo {
            self.truth.redo()
        } else {
            self.truth.undo()
        };
        if changed {
            self.selected = self.selected.filter(|&id| self.truth.object(id).is_some());
            self.revision += 1;
        }
    }

    fn finish_edit(&mut self, before: usize) {
        if self.truth.journal().len() != before {
            if self.saved_at.is_some_and(|saved| saved > before) {
                self.saved_at = None;
            }
            self.revision += 1;
        }
    }

    pub fn refresh_assets(&mut self) {
        let local_assets = self
            .path
            .as_deref()
            .and_then(Path::parent)
            .is_some_and(|p| p.join("assets").is_dir());
        if self.project.root.as_os_str().is_empty() || local_assets {
            self.assets.refresh(self.path.as_deref());
        } else {
            self.assets
                .refresh(Some(&self.project.root.join("project.ron")));
        }
        self.revision += 1;
    }

    pub fn assign_mesh(
        &mut self,
        id: ObjectId,
        name: &str,
        guid: Option<engine_asset::AssetGuid>,
    ) -> Result<(), String> {
        if !self
            .fields(id)
            .iter()
            .any(|field| field.name == name && crate::assets::mesh_field(field))
        {
            return Err(format!("{name} is not a mesh field."));
        }
        let before = self.truth.journal().len();
        match guid {
            Some(guid) => {
                self.assets.mesh(guid).map_err(|error| error.to_string())?;
                self.truth.set_property(id, name, &MeshAsset(guid))
            }
            None => self.truth.clear_property(id, name),
        }
        .map_err(|error| error.to_string())?;
        self.finish_edit(before);
        Ok(())
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn is_dirty(&self) -> bool {
        Some(self.truth.journal().len()) != self.saved_at
    }

    pub fn open(&mut self, path: &Path) -> Result<(), String> {
        let path = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let manifest = if path.is_dir() {
            path.join("project.ron")
        } else {
            path
        };
        if manifest
            .file_name()
            .is_some_and(|name| name == "project.ron")
        {
            let project = crate::project::Project::open(&manifest)?;
            if let Some(scene) = &project.scene {
                self.open_scene(&project.root.join(scene), Some(&project))?;
            } else {
                self.reset();
            }
            self.project = project;
        } else {
            let owner = manifest
                .ancestors()
                .skip(1)
                .map(|dir| dir.join("project.ron"))
                .find(|file| file.is_file());
            let project = owner
                .as_deref()
                .map(crate::project::Project::open)
                .transpose()?;
            self.open_scene(&manifest, project.as_ref())?;
            self.project = project.unwrap_or_default();
        }
        self.refresh_assets();
        Ok(())
    }

    fn read_scene(
        &self,
        path: &Path,
        project: Option<&crate::project::Project>,
    ) -> Result<(PathBuf, Truth<'registry>), String> {
        (|| -> Result<_, Box<dyn std::error::Error>> {
            let path = fs::canonicalize(path)?;
            let scene = fs::read_to_string(&path)?;
            let truth = Truth::from_ron(self.truth.registry(), &scene)?;
            // Truth decodes fragments lazily. Check the editor's names before
            // replacing the current document so invalid files remain repairable.
            for (_, node) in truth.objects() {
                if let Some(project) = project {
                    project.validate(&crate::project::attachments(node)?)?;
                }
                if let Some(name) = node.property("name")
                    && let Err(error) = name.read::<String>()
                    && !matches!(error, TruthError::PropertyType { .. })
                {
                    return Err(error.into());
                }
            }
            Ok((path, truth))
        })()
        .map_err(|error| format!("{}: {error}", path.display()))
    }

    pub fn save_setting(
        &mut self,
        setting: crate::project::Setting,
        value: &str,
    ) -> Result<(), String> {
        if setting == crate::project::Setting::Scene && !value.trim().is_empty() {
            self.read_scene(&self.project.root.join(value), Some(&self.project))?;
        }
        self.project.save_setting(setting, value)
    }

    fn open_scene(
        &mut self,
        path: &Path,
        project: Option<&crate::project::Project>,
    ) -> Result<(), String> {
        let (path, truth) = self.read_scene(path, project)?;
        self.selected = self
            .selected
            .filter(|&id| self.path.as_ref() == Some(&path) && truth.object(id).is_some());
        self.truth = truth;
        self.path = Some(path);
        self.saved_at = Some(0);
        Ok(())
    }

    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let saved = (|| -> Result<_, Box<dyn std::error::Error>> {
            let directory = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            let name = path.file_name().ok_or("expected a scene file name")?;
            let directory = fs::canonicalize(directory)?;
            let path = directory.join(name);
            let ron = self.truth.to_ron()?;
            let mut pending = tempfile::NamedTempFile::new_in(directory)?;
            pending.write_all(ron.as_bytes())?;
            pending.as_file().sync_all()?;
            if self.path.as_ref() == Some(&path) {
                pending.persist(&path)?;
            } else {
                pending.persist_noclobber(&path)?;
            }
            Ok(path)
        })()
        .map_err(|error| format!("{}: {error}", path.display()))?;
        let changed_path = self.path.as_ref() != Some(&saved);
        self.path = Some(saved);
        if changed_path {
            self.refresh_assets();
        }
        self.saved_at = Some(self.truth.journal().len());
        Ok(())
    }

    pub fn add_primitive(
        &mut self,
        shape: engine_scene::PrimitiveShape,
        colliders: bool,
    ) -> Result<(), String> {
        if colliders {
            let (resolved, _) = self.resolved()?;
            let world = crate::primitive::parent_matrix(&resolved, self.selected)?;
            engine_physics::primitive_collider(shape, world, false)?;
        }
        let id = ObjectId::new_v4();
        let before = self.truth.journal().len();
        self.truth
            .create_primitive(id, self.selected, shape, colliders.then_some(false))
            .map_err(|e| e.to_string())?;
        self.selected = Some(id);
        self.finish_edit(before);
        Ok(())
    }

    pub fn add(&mut self) -> Result<(), TruthError> {
        let id = ObjectId::new_v4();
        let before = self.truth.journal().len();
        self.truth.create::<LevelNode>(id, self.selected)?;
        self.selected = Some(id);
        self.finish_edit(before);
        Ok(())
    }

    pub fn name(&self, id: ObjectId) -> String {
        if let Ok(instance) = self.truth.prefab(id) {
            return self
                .assets
                .source(instance.asset())
                .map(|asset| asset.path.display().to_string())
                .unwrap_or_else(|| format!("Missing prefab {}", instance.asset()));
        }
        self.truth
            .object(id)
            .and_then(|object| object.property("name"))
            .and_then(|value| value.read().ok())
            .or_else(|| {
                self.truth
                    .object(id)?
                    .property("shape")?
                    .read::<String>()
                    .ok()
            })
            .unwrap_or_else(|| "Node".to_owned())
    }

    pub fn rename(&mut self, id: ObjectId, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err("Enter a nonempty name without control characters.".into());
        }
        let before = self.truth.journal().len();
        self.truth
            .set_property(id, "name", &name.to_owned())
            .map_err(|error| error.to_string())?;
        self.finish_edit(before);
        Ok(())
    }

    pub fn reparent(&mut self, id: ObjectId, parent: Option<ObjectId>) -> Result<(), TruthError> {
        let before = self.truth.journal().len();
        self.truth.reparent(id, parent)?;
        self.finish_edit(before);
        Ok(())
    }

    pub fn delete(&mut self, id: ObjectId) -> Result<(), TruthError> {
        let parent = self.truth.object(id).and_then(|node| node.parent());
        let before = self.truth.journal().len();
        self.truth.delete(id)?;
        self.finish_edit(before);
        if self
            .selected
            .is_some_and(|id| self.truth.object(id).is_none())
        {
            self.selected = parent;
        }
        Ok(())
    }

    pub fn hierarchy(&self) -> Vec<Row> {
        let mut pending: Vec<_> = self
            .truth
            .objects()
            .filter_map(|(id, object)| object.parent().is_none().then_some((id, 0)))
            .collect();
        pending.reverse();
        let mut rows = Vec::with_capacity(self.truth.objects().len());
        while let Some((id, depth)) = pending.pop() {
            let object = self
                .truth
                .object(id)
                .expect("hierarchy points to live nodes");
            let sibling_start = pending.len();
            pending.extend(object.children().map(|child| (child, depth + 1)));
            pending[sibling_start..].reverse();
            rows.push(Row { id, depth });
        }
        rows
    }

    pub fn len(&self) -> usize {
        self.truth.objects().len()
    }
}

fn is_name_field(field: &Field) -> bool {
    field.name == "name" && field.type_id == TypeId::of::<String>()
}

#[cfg(test)]
mod tests;
