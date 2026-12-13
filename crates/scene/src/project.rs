//! Data exchanged between project authoring tools and native Play executables.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ProjectValue {
    Text(String),
    Number(f64),
    Bool(bool),
}

pub type ProjectFields = BTreeMap<String, ProjectValue>;
pub type ProjectComponents = BTreeMap<String, ProjectFields>;

/// Payload of a node in a project Play snapshot. Mesh references retain their GUID.
#[derive(Debug, Serialize, Deserialize)]
pub struct ProjectNode {
    pub id: String,
    pub name: Option<String>,
    pub position: Option<[f32; 3]>,
    pub rotation: Option<[f32; 3]>,
    pub scale: Option<[f32; 3]>,
    pub mesh: Option<String>,
    pub components: ProjectComponents,
    /// Settings authored in the editor's subsystem panels.
    #[serde(default)]
    pub systems: NodeSystems,
}

/// Extended Play payload. The original ProjectNode remains source compatible
/// for custom hosts. Its wire fields keep their names and meanings.
#[derive(Debug, Serialize, Deserialize)]
pub struct PlayNode {
    pub id: String,
    pub name: Option<String>,
    pub position: Option<[f32; 3]>,
    pub rotation: Option<[f32; 3]>,
    pub scale: Option<[f32; 3]>,
    pub mesh: Option<String>,
    pub components: ProjectComponents,
    #[serde(default)]
    pub systems: NodeSystems,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primitive: Option<PlayPrimitive>,
}

/// Resolved visual geometry. Columns preserve inherited scale and shear.
#[derive(Debug, Serialize, Deserialize)]
pub struct PlayPrimitive {
    pub shape: crate::PrimitiveShape,
    pub world: [[f32; 4]; 4],
    pub tint: [f32; 4],
    pub collider: Option<ProjectCollider>,
}

/// Final dimensions in world units. Never multiply by the node scale again.
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectCollider {
    pub geometry: ColliderGeometry,
    pub sensor: bool,
}

#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub enum ColliderGeometry {
    Box { half_extents: [f32; 3] },
    Sphere { radius: f32 },
    CylinderY { half_height: f32, radius: f32 },
}

impl From<&BoxCollider> for ProjectCollider {
    fn from(value: &BoxCollider) -> Self {
        Self {
            geometry: ColliderGeometry::Box {
                half_extents: value.half_extents,
            },
            sensor: value.sensor,
        }
    }
}

/// Optional built-in settings. Older scenes and project-specific hosts can omit them.
#[derive(Default, Debug, Serialize, Deserialize)]
pub struct NodeSystems {
    /// Perspective lens on this node's transform.
    pub camera: Option<CameraSettings>,
    /// Directional lighting for the game view.
    pub light: Option<LightSettings>,
    /// PBR surface for the node's geometry.
    pub material: Option<MaterialSettings>,
    /// Motion model of the node's rigid body.
    pub body: Option<Body>,
    /// Collision volume in local space when attached to a body.
    pub collider: Option<BoxCollider>,
    /// XML widget tree for a game overlay.
    pub layout: Option<String>,
    /// CSS applied to this node's widget tree.
    pub style: Option<String>,
    /// Physical key name assigned to the game's action.
    pub input: Option<String>,
    /// Resolved source path for the audio clip assigned to this node.
    pub audio: Option<std::path::PathBuf>,
}

/// Perspective projection parameters in world units and degrees.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraSettings {
    /// Vertical field of view in degrees.
    pub fov_degrees: f32,
    /// Distance to the near clipping plane.
    pub near: f32,
    /// Distance to the far clipping plane.
    pub far: f32,
}

/// A white directional light.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightSettings {
    /// World-space vector pointing toward the light.
    pub direction: [f32; 3],
    /// Nonnegative linear light intensity.
    pub intensity: f32,
}

/// Surface parameters in the metallic-roughness workflow.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialSettings {
    /// Linear RGB base color.
    pub color: [f32; 3],
    /// Metalness from zero to one.
    pub metallic: f32,
    /// Perceptual roughness from zero to one.
    pub roughness: f32,
}

/// Authored rigid body motion model.
#[derive(Debug, Serialize, Deserialize)]
pub enum Body {
    /// Immovable body.
    Fixed,
    /// Body advanced by the physics simulation.
    Dynamic,
    /// Body moved by game logic.
    Kinematic,
}

/// Box collision or overlap volume.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxCollider {
    /// Distances from the center to the faces along each axis.
    pub half_extents: [f32; 3],
    /// Report overlaps without blocking motion.
    pub sensor: bool,
}
