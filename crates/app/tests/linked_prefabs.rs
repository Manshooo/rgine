#![cfg(feature = "hot-reload")]

use std::{collections::BTreeMap, fs, io, path::PathBuf};

use engine_app::{
    App,
    hot_reload::{LiveScene, SceneIssue},
};
use engine_asset::AssetGuid;
use engine_core::{Reflect, TypeRegistry};
use engine_ecs::{ChildOf, Component, World};
use engine_scene::{ObjectId, PrefabInstance, SceneTypeName, Truth, register_prefabs};

const GUID: AssetGuid = AssetGuid::from_u128(100);
const ROOT: ObjectId = ObjectId::from_u128(1);
const CHILD: ObjectId = ObjectId::from_u128(2);
const INSERTED: ObjectId = ObjectId::from_u128(3);
const PLACEMENTS: [ObjectId; 2] = [ObjectId::from_u128(10), ObjectId::from_u128(20)];

#[derive(Reflect, Component, Clone, Copy, Debug, PartialEq)]
struct Unit {
    health: u32,
    team: u32,
    shield: bool,
}

#[derive(Component)]
struct Shield;
#[derive(Component, Debug)]
struct Damage(u32);

struct Game<'a> {
    dir: tempfile::TempDir,
    registry: &'a TypeRegistry,
    prefab: Truth<'a>,
    scene: Truth<'a>,
}

fn registry() -> TypeRegistry {
    let mut registry = TypeRegistry::default();
    register_prefabs(&mut registry);
    registry
        .register_reflect::<Unit>()
        .insert_metadata(SceneTypeName("game.unit"));
    registry
}

impl<'a> Game<'a> {
    fn new(registry: &'a TypeRegistry) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut prefab = Truth::new(registry);
        prefab.create::<Unit>(ROOT, None).unwrap();
        prefab.create::<Unit>(CHILD, Some(ROOT)).unwrap();
        prefab.set_property(CHILD, "health", &50_u32).unwrap();
        prefab.set_property(CHILD, "shield", &true).unwrap();
        let mut scene = Truth::new(registry);
        for (id, team) in PLACEMENTS.into_iter().zip([1_u32, 2]) {
            let mut link = PrefabInstance::new(GUID, ROOT);
            link.set_override(&prefab, CHILD, "team", &team).unwrap();
            scene.create_prefab(id, None, link).unwrap();
        }
        let game = Self {
            dir,
            registry,
            prefab,
            scene,
        };
        game.write("level.ron", game.scene.to_ron().unwrap());
        game.save_prefab();
        game.index("unit.ron");
        game
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        fs::write(self.dir.path().join(name), text).unwrap();
    }

    fn save_prefab(&self) {
        self.write("unit.ron", self.prefab.to_ron().unwrap());
    }

    fn index(&self, file: &str) {
        self.write(
            "index.ron",
            ron::to_string(&BTreeMap::from([(GUID, file)])).unwrap(),
        );
    }

    fn load(&self, world: &mut World) -> io::Result<LiveScene<'a, Unit>> {
        let dir = self.dir.path().to_owned();
        LiveScene::load(
            world,
            self.registry,
            dir.join("level.ron"),
            move |guid, inputs| {
                let path = dir.join("index.ron");
                let bytes = inputs
                    .read(&path)
                    .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
                let index: BTreeMap<AssetGuid, PathBuf> = ron::de::from_bytes(&bytes)
                    .map_err(|e| io::Error::other(format!("{}: {e}", path.display())))?;
                Ok(index.get(&guid).map(|file| dir.join(file)))
            },
            |_, node, _| {
                let number = |field: &str| {
                    node.property(field)
                        .map(|v| v.read::<u32>())
                        .transpose()
                        .map_err(|e| SceneIssue::field(field, e))
                };
                let team = number("team")?.unwrap_or_default();
                if team > 2 {
                    return Err(SceneIssue::field("team", "unknown team"));
                }
                Ok(Unit {
                    team,
                    health: number("health")?.unwrap_or(100),
                    shield: node
                        .property("shield")
                        .map(|v| v.read())
                        .transpose()
                        .map_err(|e| SceneIssue::field("shield", e))?
                        .unwrap_or_default(),
                })
            },
            |commands, unit, _| {
                commands.insert(*unit);
                if unit.shield {
                    commands.insert(Shield);
                } else {
                    commands.remove::<Shield>();
                }
                if unit.health == 0 {
                    return Err(SceneIssue::field("health", "zero health"));
                }
                Ok(())
            },
        )
    }
}

fn ids(source: ObjectId) -> [ObjectId; 2] {
    PLACEMENTS.map(|id| PrefabInstance::new(GUID, ROOT).node_id(id, source))
}

#[test]
fn edits_reconcile_both_placements_in_the_application_world() {
    let registry = registry();
    let mut game = Game::new(&registry);
    let mut app = App::new();
    let world = app.world_mut();
    let mut live = game.load(world).unwrap();
    let children = ids(CHILD).map(|id| live.entity(world, id).unwrap());
    let roots = PLACEMENTS.map(|id| live.entity(world, id).unwrap());
    for child in children {
        world.insert(child, Damage(7)).unwrap();
        assert!(world.get::<Shield>(child).is_some());
    }
    game.prefab.set_property(CHILD, "health", &80_u32).unwrap();
    game.save_prefab();
    assert!(live.refresh_if_changed(world).unwrap());
    for (child, team) in children.into_iter().zip([1, 2]) {
        let unit = world.get::<Unit>(child).unwrap();
        assert_eq!((unit.health, unit.team), (80, team));
        assert_eq!(world.get::<Damage>(child).unwrap().0, 7);
    }

    game.prefab.clear_property(CHILD, "shield").unwrap();
    game.prefab.create::<Unit>(INSERTED, Some(ROOT)).unwrap();
    game.prefab.reparent(CHILD, Some(INSERTED)).unwrap();
    game.save_prefab();
    assert!(live.refresh_if_changed(world).unwrap());
    let added = ids(INSERTED).map(|id| live.entity(world, id).unwrap());
    for i in 0..2 {
        assert!(
            world
                .relation_targets::<ChildOf>(children[i])
                .eq([added[i]])
        );
        assert!(world.relation_targets::<ChildOf>(added[i]).eq([roots[i]]));
        assert_eq!(live.object(world, added[i]), Some(ids(INSERTED)[i]));
    }
    game.prefab.reparent(CHILD, Some(ROOT)).unwrap();
    game.prefab.delete(INSERTED).unwrap();
    game.save_prefab();
    assert!(live.refresh_if_changed(world).unwrap());
    for i in 0..2 {
        let child = children[i];
        assert!(!world.contains(added[i]));
        assert!(live.entity(world, ids(INSERTED)[i]).is_none());
        assert_eq!(live.entity(world, ids(CHILD)[i]), Some(child));
        assert!(world.relation_targets::<ChildOf>(child).eq([roots[i]]));
        assert_eq!(
            *world.get::<Unit>(child).unwrap(),
            Unit {
                health: 80,
                team: i as u32 + 1,
                shield: false
            }
        );
        assert!(world.get::<Shield>(child).is_none());
        assert_eq!(world.get::<Damage>(child).unwrap().0, 7);
    }
}

#[test]
fn rejected_candidates_track_their_own_origins_and_retry_only_on_change() {
    let registry = registry();
    let mut game = Game::new(&registry);
    let mut world = World::new();
    game.write("index.ron", "{}");
    assert!(game.load(&mut world).is_err());
    assert_eq!(world.entity_count(), 0);
    game.index("unit.ron");
    let mut live = game.load(&mut world).unwrap();
    let child = live.entity(&world, ids(CHILD)[0]).unwrap();
    let parent = live.entity(&world, PLACEMENTS[0]).unwrap();
    let rejected = |live: &mut LiveScene<Unit>, world: &mut World, expected: &[&str]| {
        let tick = world.tick();
        let error = live.refresh_if_changed(world).unwrap_err().to_string();
        for part in expected {
            assert!(error.contains(part), "missing {part} in {error}");
        }
        assert!(!live.refresh_if_changed(world).unwrap());
        assert_eq!(world.tick(), tick);
        assert_eq!(world.entity_count(), 4);
        assert_eq!(live.entity(world, ids(CHILD)[0]), Some(child));
        assert!(world.relation_targets::<ChildOf>(child).eq([parent]));
        assert_eq!(world.get::<Unit>(child).unwrap().health, 50);
    };
    game.write("index.ron", "broken");
    rejected(&mut live, &mut world, &["index.ron", &GUID.to_string()]);
    game.write("index.ron", "{}");
    rejected(
        &mut live,
        &mut world,
        &["unmapped", &GUID.to_string(), &PLACEMENTS[0].to_string()],
    );
    game.index("unit.ron");
    assert!(live.refresh_if_changed(&mut world).unwrap());

    game.write("unit.ron", "broken");
    rejected(&mut live, &mut world, &["unit.ron", &GUID.to_string()]);
    game.save_prefab();
    assert!(live.refresh_if_changed(&mut world).unwrap());

    game.prefab.create::<Unit>(INSERTED, Some(ROOT)).unwrap();
    game.prefab.set_property(CHILD, "health", &0_u32).unwrap();
    game.save_prefab();
    rejected(
        &mut live,
        &mut world,
        &[
            "unit.ron",
            "zero health",
            &CHILD.to_string(),
            &PLACEMENTS[0].to_string(),
            &ids(CHILD)[0].to_string(),
        ],
    );
    game.prefab.delete(INSERTED).unwrap();
    game.prefab.set_property(CHILD, "health", &50_u32).unwrap();
    game.save_prefab();
    assert!(live.refresh_if_changed(&mut world).unwrap());

    // A new override on just the second instance exists only in the rejected candidate.
    let id = PLACEMENTS[1];
    let original = game.scene.prefab(id).unwrap();
    for (field, value, reason) in [
        ("health", 0_u32, "zero health"),
        ("team", 3, "unknown team"),
    ] {
        let mut link = original.clone();
        link.set_override(&game.prefab, CHILD, field, &value)
            .unwrap();
        game.scene.update_prefab(id, &link).unwrap();
        game.write("level.ron", game.scene.to_ron().unwrap());
        rejected(
            &mut live,
            &mut world,
            &[
                "level.ron",
                field,
                reason,
                &id.to_string(),
                &ids(CHILD)[1].to_string(),
            ],
        );
    }
    game.scene.update_prefab(id, &original).unwrap();
    game.write("level.ron", game.scene.to_ron().unwrap());
    assert!(live.refresh_if_changed(&mut world).unwrap());

    game.index("new.ron");
    rejected(&mut live, &mut world, &["new.ron", &GUID.to_string()]);
    game.write("unit.ron", "still watched");
    rejected(&mut live, &mut world, &["new.ron"]);
    game.prefab.set_property(CHILD, "health", &91_u32).unwrap();
    game.write("new.ron", game.prefab.to_ron().unwrap());
    assert!(live.refresh_if_changed(&mut world).unwrap());
    assert_eq!(world.get::<Unit>(child).unwrap().health, 91);
    game.save_prefab();
    assert!(!live.refresh_if_changed(&mut world).unwrap());
}
