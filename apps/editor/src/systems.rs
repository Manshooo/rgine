use crate::project::read;
use crate::{assets::Assets, inspector::register_ron};
use engine_asset::AssetGuid;
use engine_core::{TypeRegistry, glam::Vec3};
use engine_platform::KeyCode;
use engine_scene::{TruthObject, project::*};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Section {
    Primitives,
    Rendering,
    Physics,
    Interface,
    Input,
    Audio,
    Logic,
    Project,
    Tools,
}

impl Section {
    pub const ALL: [(Self, &'static str); 9] = [
        (Self::Primitives, "Create primitive"),
        (Self::Rendering, "Rendering"),
        (Self::Physics, "Physics"),
        (Self::Interface, "Game UI"),
        (Self::Input, "Input"),
        (Self::Audio, "Audio"),
        (Self::Logic, "Game logic"),
        (Self::Project, "Project launch"),
        (Self::Tools, "Development tools"),
    ];

    pub fn fields(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Rendering => &[
                ("camera", "(fov_degrees:60,near:0.1,far:100)"),
                ("light", "(direction:(-1,1,0),intensity:2)"),
                ("material", "(color:(0.3,0.7,0.9),metallic:0,roughness:0.5)"),
            ],
            Self::Physics => &[
                ("body", "Dynamic"),
                ("collider", "(half_extents:(0.5,0.5,0.5),sensor:false)"),
            ],
            Self::Interface => &[
                (
                    "layout",
                    r#"<ui><panel><label text="Playing" /></panel></ui>"#,
                ),
                ("style", "label { color: white; font-size: 24px; }"),
            ],
            Self::Input => &[("input", "Space")],
            Self::Audio => &[("audio", "")],
            _ => &[],
        }
    }

    pub fn default_input(name: &str) -> Option<&'static str> {
        Self::ALL
            .iter()
            .flat_map(|(s, _)| s.fields())
            .find(|(key, _)| *key == name)
            .map(|(_, v)| *v)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct AudioClip(pub AssetGuid);

fn camera(c: &CameraSettings) -> Result<(), &'static str> {
    (c.fov_degrees > 0.0
        && c.fov_degrees < 180.0
        && c.near > 0.0
        && c.far.is_finite()
        && c.far > c.near)
        .then_some(())
        .ok_or("Expected a FOV between 0 and 180 and 0 < near < far")
}
fn light(l: &LightSettings) -> Result<(), &'static str> {
    (Vec3::from(l.direction).try_normalize().is_some()
        && l.intensity.is_finite()
        && l.intensity >= 0.0)
        .then_some(())
        .ok_or("Expected a nonzero finite direction and nonnegative intensity")
}
fn material(m: &MaterialSettings) -> Result<(), &'static str> {
    m.color
        .iter()
        .chain([&m.metallic, &m.roughness])
        .all(|v| (0.0..=1.0).contains(v))
        .then_some(())
        .ok_or("Material values must be between zero and one")
}
fn collider(c: &BoxCollider) -> Result<(), &'static str> {
    c.half_extents
        .iter()
        .all(|v| v.is_finite() && *v > 0.0)
        .then_some(())
        .ok_or("Half extents must be finite and positive")
}
pub fn register(registry: &mut TypeRegistry) {
    register_ron::<CameraSettings>(registry, camera);
    register_ron::<LightSettings>(registry, light);
    register_ron::<MaterialSettings>(registry, material);
    register_ron::<BoxCollider>(registry, collider);
    register_ron::<Body>(registry, |_| Ok(()));
    register_ron::<AudioClip>(registry, |_| Ok(()));
}

pub fn validate_text(name: &str, value: &str) -> Result<(), String> {
    match name {
        "layout" => engine_ui::WidgetTree::parse("layout", value)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        "style" => engine_ui::StyleSheet::parse("style", value)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        "input" => ron::from_str::<KeyCode>(value)
            .map(|_| ())
            .map_err(|e| format!("Expected a physical key such as Space or KeyE: {e}")),
        _ => Ok(()),
    }
}

pub fn compile(node: &TruthObject, assets: &Assets) -> Result<NodeSystems, String> {
    let systems = NodeSystems {
        camera: read(node, "camera")?,
        light: read(node, "light")?,
        material: read(node, "material")?,
        body: read(node, "body")?,
        collider: read(node, "collider")?,
        layout: read(node, "layout")?,
        style: read(node, "style")?,
        input: read(node, "input")?,
        audio: read::<AudioClip>(node, "audio")?
            .map(|clip| assets.wav(clip.0))
            .transpose()?,
    };
    if let Some(v) = &systems.camera {
        camera(v)?;
    }
    if let Some(v) = &systems.light {
        light(v)?;
    }
    if let Some(v) = &systems.material {
        material(v)?;
    }
    if let Some(v) = &systems.collider {
        collider(v)?;
    }
    for (key, value) in [
        ("layout", &systems.layout),
        ("style", &systems.style),
        ("input", &systems.input),
    ] {
        if let Some(value) = value {
            validate_text(key, value)?;
        }
    }
    Ok(systems)
}
