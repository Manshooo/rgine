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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use engine_platform::{Commands, InputTimestamp, WindowDesc};
    use engine_scene::ObjectId;

    use super::*;
    use crate::document::registry;

    fn add_piece(
        document: &mut Document<'_>,
        name: &str,
        kind: &str,
        position: &str,
        size: &str,
    ) -> ObjectId {
        document.selected = None;
        document.add().unwrap();
        let id = document.selected.unwrap();
        for (field, value) in [
            ("name", name),
            ("kind", kind),
            ("position", position),
            ("scale", size),
        ] {
            document.edit_field(id, field, value).unwrap();
        }
        id
    }

    fn build_level(document: &mut Document<'_>) -> ObjectId {
        add_piece(document, "Start", "Start", "(-3, 0.47, 0)", "(1, 1, 1)");
        add_piece(document, "Floor", "Platform", "(0, -0.5, 0)", "(12, 1, 5)");
        add_piece(
            document,
            "Gate",
            "Checkpoint",
            "(3, 0.5, 0)",
            "(0.8, 1, 0.8)",
        );
        add_piece(document, "Coin", "Coin", "(-1, 0.47, 0)", "(0.6, 0.6, 0.2)")
    }

    #[test]
    fn saved_level_reopens_and_plays_in_an_isolated_world() {
        let registry = registry();
        let mut document = Document::new(&registry);
        assert!(PlayWorld::new(&document).is_err());
        let coin = build_level(&mut document);
        document
            .edit_field(coin, "position", "(-1.5, 0.47, 0)")
            .unwrap();
        let decoration = add_piece(
            &mut document,
            "Marker",
            "Decoration",
            "(3, 1, -1)",
            "(1, 1, 1)",
        );
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("playable.scene.ron");
        let assets = directory.path().join("assets");
        std::fs::create_dir(&assets).unwrap();
        std::fs::write(
            assets.join("marker.gltf"),
            include_bytes!("../../../crates/asset/tests/fixtures/marker.gltf"),
        )
        .unwrap();
        std::fs::write(
            assets.join("marker.bin"),
            include_bytes!("../../../crates/asset/tests/fixtures/marker.bin"),
        )
        .unwrap();
        document.save(&path).unwrap();
        let mesh = document.assets.entries(true)[0].0;
        document
            .assign_mesh(decoration, "mesh", Some(mesh))
            .unwrap();
        document.save(&path).unwrap();
        let saved = document.truth().to_ron().unwrap();
        document.reset();
        document.open(&path).unwrap();
        assert_eq!(document.truth().to_ron().unwrap(), saved);

        let mut play = PlayWorld::new(&document).unwrap();
        assert!(play.scene.camera.is_some());
        let objects = play.scene.objects.len();
        assert_eq!(objects, 5);
        assert_eq!(play.game.coins(), (0, 1));
        let mut windows = Vec::new();
        Commands::default().create_windows(&[WindowDesc::default()], &mut windows);
        let viewport = Viewport::new([960, 630], 1.0).unwrap();
        let key_event = |code| InputEvent {
            window: windows[0],
            timestamp: InputTimestamp::Received(Duration::ZERO),
            input: Input::Key {
                key: PhysicalKey::Code(code),
                pressed: true,
                repeat: false,
            },
        };
        let step = Duration::from_nanos(16_666_667);
        for _ in 0..12 {
            play.game.simulation.advance(step);
        }
        assert!(!play.input(key_event(KeyCode::KeyD), viewport));
        for _ in 0..120 {
            play.game.simulation.advance(step);
            if play.game.coins().0 == 1 {
                break;
            }
        }
        assert_eq!(play.game.coins(), (1, 1));
        play.game.simulation.extract_scene(&mut play.scene);
        assert_eq!(play.scene.objects.len(), objects - 1);
        assert!(play.input(key_event(KeyCode::Escape), viewport));
        drop(play);
        assert_eq!(document.truth().to_ron().unwrap(), saved);
        assert!(!document.is_dirty());
        let replay = PlayWorld::new(&document).unwrap();
        assert_eq!(replay.game.coins(), (0, 1));
        assert_eq!(replay.scene.objects.len(), objects);
    }

    #[test]
    #[ignore = "run directly to measure the Play entry budget"]
    fn play_entry_latency() {
        let registry = registry();
        let mut document = Document::new(&registry);
        build_level(&mut document);
        for index in 0..64 {
            add_piece(
                &mut document,
                "Decoration",
                "Decoration",
                &format!("({index}, 1, -3)"),
                "(1, 1, 1)",
            );
        }
        let start = Instant::now();
        let world = PlayWorld::new(&document).unwrap();
        let elapsed = start.elapsed();
        println!("Play entry to renderable scene (68 nodes): {elapsed:?}");
        assert!(
            elapsed < Duration::from_secs(2),
            "Play entry exceeded 2 seconds"
        );
        assert_eq!(world.scene.objects.len(), 68);
    }
}
