#[cfg(test)]
mod tests;

use crate::{
    gizmo::{Pose, Scale},
    project::read,
};
use engine_core::glam::{Mat4, Quat, Vec3};
use engine_physics::primitive_collider;
use engine_scene::{
    ObjectId, PrimitiveNode, Truth, TruthObject, lower_primitive, project::PlayPrimitive,
};
use std::{fs, path::PathBuf};

pub fn is_primitive(truth: &Truth<'_>, node: &TruthObject) -> bool {
    truth
        .registry()
        .get::<PrimitiveNode>()
        .is_some_and(|ty| ty.key() == node.type_key())
}

fn lower(id: ObjectId, node: &TruthObject) -> Result<engine_scene::PrimitiveSpawn, String> {
    if node.property("shape").is_none() {
        return Err(format!(
            "primitive {id}: missing shape (cube, plane, cylinder or sphere)"
        ));
    }
    lower_primitive(id, node).map_err(|e| e.to_string())
}

// Level nodes already use world coordinates. Only ADR 0038 nodes inherit
// their parent's transform. Walk upward so forward references work too.
pub fn parent_matrix(truth: &Truth<'_>, mut parent: Option<ObjectId>) -> Result<Mat4, String> {
    let mut matrix = Mat4::IDENTITY;
    while let Some(id) = parent {
        let node = truth
            .object(id)
            .ok_or_else(|| format!("Missing parent {id}"))?;
        if !is_primitive(truth, node) {
            let pose = Pose {
                position: read::<[f32; 3]>(node, "position")?
                    .unwrap_or_default()
                    .into(),
                rotation: read::<[f32; 3]>(node, "rotation")?
                    .unwrap_or_default()
                    .into(),
                scale: read::<Scale>(node, "scale")?.map_or(Vec3::ONE, |s| s.0.into()),
            };
            matrix = pose.matrix() * matrix;
            break;
        }
        matrix = local_matrix(lower(id, node)?) * matrix;
        parent = node.parent();
    }
    Ok(matrix)
}

fn local_matrix(spawn: engine_scene::PrimitiveSpawn) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        spawn.scale.into(),
        Quat::from_array(spawn.rotation),
        spawn.translation.into(),
    )
}

pub fn compile(
    truth: &Truth<'_>,
    id: ObjectId,
    node: &TruthObject,
) -> Result<PlayPrimitive, String> {
    let spawn = lower(id, node)?;
    let world = parent_matrix(truth, node.parent())? * local_matrix(spawn);
    if !world.is_finite() {
        return Err(format!("primitive {id}: non-finite world transform"));
    }
    let collider = read::<bool>(node, "collider_sensor")?
        .map(|sensor| {
            primitive_collider(spawn.shape, world, sensor)
                .map(|(geometry, _)| geometry)
                .map_err(|e| format!("primitive {id}: {e}"))
        })
        .transpose()?;
    Ok(PlayPrimitive {
        shape: spawn.shape,
        tint: spawn.tint,
        world: world.to_cols_array_2d(),
        collider,
    })
}

pub struct Preferences {
    path: Option<PathBuf>,
    pub colliders: bool,
}

impl Preferences {
    pub fn load() -> Self {
        let root = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
        Self::at(root.map(|dir| dir.join("rgine/editor/primitive-colliders.ron")))
    }

    pub fn at(path: Option<PathBuf>) -> Self {
        let colliders = path
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| ron::from_str(&text).ok())
            .unwrap_or(false);
        Self { path, colliders }
    }

    pub fn toggle(&mut self) -> Result<(), String> {
        let path = self
            .path
            .as_ref()
            .ok_or("No editor configuration directory available")?;
        let save = || -> std::io::Result<()> {
            let dir = path.parent().unwrap();
            fs::create_dir_all(dir)?;
            use std::io::Write;
            let mut file = tempfile::NamedTempFile::new_in(dir)?;
            writeln!(file, "{}", !self.colliders)?;
            file.persist(path)?;
            Ok(())
        };
        save().map_err(|e| format!("{}: {e}", path.display()))?;
        self.colliders = !self.colliders;
        Ok(())
    }
}
