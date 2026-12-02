use std::{
    collections::{HashMap, hash_map::Entry},
    time::Instant,
};

use engine_app::scene::{NodeMatrix, Renderable, Transform};
use engine_asset::ImportCache;
use engine_platform::{Input, InputEvent, KeyCode, MouseButton, PhysicalKey};
use engine_render::{
    canvas::{Vec2, Viewport},
    scene::Scene,
};
use platformer_3d::{Kind, Piece, Playtest};

use crate::{
    assets::MeshAsset,
    document::{Document, optional_field},
    gizmo::Pose,
    hierarchy::contains,
    view::Layout,
};

pub(crate) struct PlayWorld {
    pub game: Playtest,
    pub scene: Scene,
    pointer: Option<Vec2>,
    last_frame: Instant,
}

impl PlayWorld {
    pub fn new(document: &Document<'_>) -> Result<Self, String> {
        let mut fallback_index = 0;
        let mut decorations = Vec::new();
        let compiled = document
            .truth()
            .compile(|id, object, _| {
                let pose = Pose::from_authored(object, &mut fallback_index)?;
                let mut kind = optional_field::<Kind>(object, "kind")?.unwrap_or(Kind::Decoration);
                if let Some(MeshAsset(guid)) = optional_field::<MeshAsset>(object, "mesh")? {
                    if kind != Kind::Decoration {
                        return Err("assign meshes to Decoration nodes for Play".to_owned());
                    }
                    decorations.push((id, guid, pose.matrix()));
                    kind = Kind::Group;
                }
                Ok(Piece {
                    kind,
                    position: pose.position.to_array(),
                    size: pose.scale.to_array(),
                    rotation: pose.rotation.to_array(),
                })
            })
            .map_err(|error| error.to_string())?
            .into_compiled();
        let mut game = Playtest::new(&compiled).map_err(|error| error.to_string())?;
        if !decorations.is_empty() {
            let cache_dir = tempfile::tempdir().map_err(|error| error.to_string())?;
            let cache = ImportCache::new(cache_dir.path());
            let mut registered = HashMap::new();
            for (id, guid, placement) in decorations {
                let parts = match registered.entry(guid) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let parts = document
                            .assets
                            .import_mesh(guid, &cache)
                            .and_then(|prop| game.meshes.register_prop(&prop))
                            .map_err(|error| {
                                format!("{} ({id}) mesh {guid}: {error}", document.name(id))
                            })?;
                        if parts.is_empty() {
                            return Err(format!(
                                "{} ({id}) mesh {guid}: no renderable glTF geometry",
                                document.name(id)
                            ));
                        }
                        entry.insert(parts)
                    }
                };
                let world = game.simulation.world_mut();
                for part in parts {
                    let entity = world.spawn_empty();
                    world.insert(entity, Transform::default()).unwrap();
                    world
                        .insert(entity, NodeMatrix(placement * part.transform))
                        .unwrap();
                    world
                        .insert(
                            entity,
                            Renderable {
                                mesh: part.mesh,
                                color: part.color,
                            },
                        )
                        .unwrap();
                }
            }
        }
        let mut scene = Scene::default();
        game.simulation.extract_scene(&mut scene);
        Ok(Self {
            game,
            scene,
            pointer: None,
            last_frame: Instant::now(),
        })
    }

    pub fn advance(&mut self) {
        let now = Instant::now();
        self.game
            .simulation
            .advance(now.duration_since(self.last_frame));
        self.last_frame = now;
        self.game.simulation.extract_scene(&mut self.scene);
    }

    pub fn input(&mut self, event: InputEvent, viewport: Viewport) -> bool {
        match event.input {
            Input::Key {
                key: PhysicalKey::Code(KeyCode::Escape),
                pressed: true,
                ..
            } => return true,
            Input::PointerMoved { x, y } => {
                self.pointer = Some(Vec2::new(x as f32, y as f32) / viewport.display_scale());
            }
            Input::MouseButton {
                button: MouseButton::Left,
                pressed: true,
            } => {
                let stop = Layout::new(viewport.logical_size()).stop_play;
                return self.pointer.is_some_and(|pointer| contains(stop, pointer));
            }
            Input::Cancelled => {
                self.pointer = None;
                self.game.simulation.queue_input([event]);
            }
            Input::Key {
                key:
                    PhysicalKey::Code(
                        KeyCode::KeyA
                        | KeyCode::KeyD
                        | KeyCode::ArrowLeft
                        | KeyCode::ArrowRight
                        | KeyCode::Space,
                    ),
                ..
            } => {
                self.game.simulation.queue_input([event]);
            }
            _ => {}
        }
        false
    }
}
