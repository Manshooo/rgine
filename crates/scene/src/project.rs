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
}
