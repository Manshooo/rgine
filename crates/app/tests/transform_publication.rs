//! Run with cargo test --release -p engine-app --test transform_publication -- --ignored --nocapture
use std::time::Instant;

use engine_app::{
    core::glam::Quat,
    ecs::{ChildOf, Entity, World},
    scene::{LocalTransform, publish_transforms},
};

#[derive(Default)]
struct Fixture {
    world: World,
    roots: Vec<Entity>,
    children: Vec<Entity>,
}

impl Fixture {
    fn node(&mut self, parent: Option<Entity>) -> Entity {
        let id = self.world.spawn_empty();
        let mut local = LocalTransform::default();
        local.translation.x = 0.5;
        local.rotation = Quat::from_rotation_y(0.01);
        self.world.insert(id, local).unwrap();
        if let Some(parent) = parent {
            self.world.add_relation::<ChildOf>(id, parent).unwrap();
            self.children.push(id);
        } else {
            self.roots.push(id);
        }
        id
    }

    fn measure(&mut self, name: &str, depth: usize, moving_roots: usize) {
        const WARMUP: usize = 100;
        const SAMPLES: usize = 1000;
        let sparse: Vec<_> = self.children.iter().copied().step_by(100).collect();
        let nodes = self.roots.len() + self.children.len();
        for (case, edits) in [
            ("still", &[][..]),
            ("sparse", sparse.as_slice()),
            ("moving", &self.roots[..moving_roots]),
        ] {
            let mut times = Vec::with_capacity(SAMPLES);
            for i in 0..WARMUP + SAMPLES {
                for &id in edits {
                    self.world
                        .get_mut::<LocalTransform>(id)
                        .unwrap()
                        .translation
                        .z += 0.01;
                }
                let start = Instant::now();
                let visited = publish_transforms(&mut self.world);
                let elapsed = start.elapsed();
                assert_eq!(visited, nodes);
                if i >= WARMUP {
                    times.push(elapsed);
                }
            }
            times.sort_unstable();
            println!(
                "{name} depth={depth} {case} edited={} visited={nodes} median={:?} p95={:?}",
                edits.len(),
                times[SAMPLES / 2],
                times[SAMPLES * 95 / 100 - 1]
            );
        }
    }
}

#[test]
#[ignore = "release timing fixture"]
fn publication() {
    let mut deep = Fixture::default();
    let mut parent = None;
    for _ in 0..1024 {
        parent = Some(deep.node(parent));
    }
    deep.measure("chain", 1024, 1);

    let mut wide = Fixture::default();
    for _ in 0..512 {
        let root = wide.node(None);
        for _ in 0..7 {
            wide.node(Some(root));
        }
    }
    wide.measure("forest", 2, 512);

    let mut colony = Fixture::default();
    for _ in 0..250 {
        let root = colony.node(None);
        let torso = colony.node(Some(root));
        for _ in 0..4 {
            colony.node(Some(torso));
        }
    }
    for _ in 0..100 {
        let root = colony.node(None);
        for _ in 0..3 {
            colony.node(Some(root));
        }
    }
    colony.measure("colony", 3, 250);
}
