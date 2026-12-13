use serde::{Deserialize, Serialize};

/// Symbolic geometry, independent of the renderer and its process-local keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrimitiveShape {
    Cube,
    Plane,
    Cylinder,
    Sphere,
}

/// Cooked parent-local pose (unit XYZW quaternion) and linear opaque-pass tint.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PrimitiveSpawn {
    pub shape: PrimitiveShape,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub tint: [f32; 4],
}

#[cfg(feature = "authoring")]
pub use authoring::*;

#[cfg(feature = "authoring")]
mod authoring {
    use super::{PrimitiveShape, PrimitiveSpawn};
    use crate::{ObjectId, SceneTypeName, TruthObject};
    use engine_core::{Reflect, TypeRegistry, reflection::TypeKey};
    use serde::de::DeserializeOwned;

    /// Reflected rgine.primitive v1. Each property can be overridden separately.
    #[derive(Reflect)]
    #[allow(dead_code)]
    pub struct PrimitiveNode {
        name: String,
        #[reflect(tooltip = "cube, plane, cylinder or sphere")]
        shape: String,
        components: crate::project::ProjectComponents,
        /// Absence means visual only. False creates a solid and true a sensor.
        #[reflect(
            display_name = "Collider sensor",
            tooltip = "Empty removes collision. Use false for a solid or true for a sensor."
        )]
        collider_sensor: bool,
        #[reflect(tooltip = "Parent-local translation (x, y, z).")]
        translation: [f32; 3],
        #[reflect(tooltip = "Parent-local quaternion (x, y, z, w).")]
        rotation: [f32; 4],
        scale: [f32; 3],
        #[reflect(tooltip = "Linear tint (r, g, b, a), each channel from 0 to 1.")]
        tint: [f32; 4],
    }

    /// Returns the registry-local key for dispatch in a game's lowerer.
    pub fn register_primitives(registry: &mut TypeRegistry) -> TypeKey {
        let ty = registry.register_reflect::<PrimitiveNode>();
        ty.insert_metadata(SceneTypeName("rgine.primitive"));
        ty.key()
    }

    #[derive(Debug, thiserror::Error)]
    #[error("primitive {object} property {field}: {reason}")]
    pub struct PrimitiveError {
        pub object: ObjectId,
        pub field: &'static str,
        pub reason: String,
    }

    /// Lower a resolved primitive. Only absent properties receive defaults.
    pub fn lower_primitive(
        object: ObjectId,
        node: &TruthObject,
    ) -> Result<PrimitiveSpawn, PrimitiveError> {
        let invalid = |field, reason: &str| PrimitiveError {
            object,
            field,
            reason: reason.into(),
        };
        let shape = match read::<String>(object, node, "shape")?
            .as_deref()
            .unwrap_or("cube")
        {
            "cube" => PrimitiveShape::Cube,
            "plane" => PrimitiveShape::Plane,
            "cylinder" => PrimitiveShape::Cylinder,
            "sphere" => PrimitiveShape::Sphere,
            other => return Err(invalid("shape", &format!("unknown shape {other:?}"))),
        };
        let translation = read(object, node, "translation")?.unwrap_or([0.0_f32; 3]);
        let rotation = read(object, node, "rotation")?.unwrap_or([0.0_f32, 0.0, 0.0, 1.0]);
        let scale = read(object, node, "scale")?.unwrap_or([1.0_f32; 3]);
        let tint = read(object, node, "tint")?.unwrap_or([1.0_f32; 4]);
        for (field, values) in [
            ("translation", translation.as_slice()),
            ("rotation", &rotation),
            ("scale", &scale),
        ] {
            if !values.iter().all(|v| v.is_finite()) {
                return Err(invalid(field, "expected finite components"));
            }
        }
        if !tint.iter().all(|v| (0.0..=1.0).contains(v)) {
            return Err(invalid("tint", "expected linear RGBA channels in [0, 1]"));
        }
        // Squaring even the smallest or largest finite f32 is safe in f64.
        let length = rotation
            .iter()
            .map(|&v| f64::from(v).powi(2))
            .sum::<f64>()
            .sqrt();
        if length == 0.0 {
            return Err(invalid("rotation", "expected a nonzero XYZW quaternion"));
        }
        Ok(PrimitiveSpawn {
            shape,
            translation,
            rotation: rotation.map(|v| (f64::from(v) / length) as f32),
            scale,
            tint,
        })
    }

    fn read<T: DeserializeOwned + 'static>(
        object: ObjectId,
        node: &TruthObject,
        field: &'static str,
    ) -> Result<Option<T>, PrimitiveError> {
        node.property(field)
            .map(|value| value.read())
            .transpose()
            .map_err(|error| PrimitiveError {
                object,
                field,
                reason: error.to_string(),
            })
    }
}
