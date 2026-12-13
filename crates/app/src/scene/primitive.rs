use engine_ecs::{Entity, World};
use engine_scene::PrimitiveSpawn;

use super::{LocalTransform, MeshRegistry, Renderable};

/// Resolve the components of an opaque primitive in the active registry.
pub fn primitive_components(
    meshes: &mut MeshRegistry,
    data: &PrimitiveSpawn,
) -> (LocalTransform, Renderable) {
    (
        LocalTransform {
            translation: data.translation.into(),
            rotation: engine_core::glam::Quat::from_array(data.rotation),
            scale: data.scale.into(),
        },
        Renderable {
            mesh: meshes.primitive(data.shape),
            color: data.tint,
        },
    )
}

/// Install on the existing entity provided by CompiledScene::instantiate.
/// Returns false for a stale handle. This adds no physics components.
pub fn install_primitive(
    world: &mut World,
    entity: Entity,
    meshes: &mut MeshRegistry,
    data: &PrimitiveSpawn,
) -> bool {
    if !world.contains(entity) {
        return false;
    }
    let (local, renderable) = primitive_components(meshes, data);
    world.insert(entity, local).unwrap();
    world.insert(entity, renderable).unwrap();
    true
}

#[cfg(test)]
mod tests;
