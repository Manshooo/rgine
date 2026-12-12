use engine_app::{
    App, GamePaused, GameTime, Simulation,
    core::glam::{DVec3, Vec3},
    ecs::World,
    platform::Input,
    reference::{FrameId, FrameSnapshot, Pose},
    runtime::RuntimeId,
    scene::{AnimationPlayer, MeshRegistry, RelativeCamera, Shot, Transform},
    surface::{CellId, Landing, LandingAction, Surface},
};

use crate::{
    Result, STEP, app,
    colony::{Colony, Event, Kind, System, advance},
    ship,
    view::{View, camera, frames, hidden, pose},
};

const DEPART: u64 = 120;
const ARRIVE: u64 = DEPART + 150;
const SAVE: u64 = 475;
const VERSION: u32 = 1;

struct Flight {
    system: System,
    bodies: [RuntimeId; 2],
    surfaces: [Surface; 2],
    landing: Landing,
    view: View,
    ship: engine_app::ecs::Entity,
    handoffs: usize,
    focus_loss: Option<u64>,
    paused_steps: usize,
}

pub fn system(seed: u64) -> (System, [RuntimeId; 2]) {
    let mut system = System::new(seed, Colony::new(seed, Kind::Temperate));
    let a = system.active();
    let b = system.add(Colony::new(
        seed.rotate_left(17) ^ 17,
        if seed.is_multiple_of(2) {
            Kind::Ice
        } else {
            Kind::Rock
        },
    ));
    (system, [a, b])
}

impl Flight {
    fn select(&mut self, frames: &FrameSnapshot, i: usize, age: u64) -> Pose {
        let id = self.bodies[i];
        let eye = camera(id, 50. - 23. * (age.min(24) as f64 / 24.));
        let grid = &mut self.surfaces[i];
        // Cast through the actual orbital and close-up cameras, not stored addresses.
        let inertial = frames.convert(eye, FrameId::root(id.frame().root)).unwrap();
        let hit = grid.pick(frames, inertial, DVec3::NEG_Z);
        let action = match age {
            0 => LandingAction::Focus,
            24..=28 => LandingAction::Hover,
            29 => LandingAction::Confirm,
            _ => return eye,
        };
        if let Some(site) = self.landing.update(grid, action, hit, |_| true) {
            assert_eq!(Some(site), self.landing.region());
            assert_eq!(Some(site), hit);
            assert_eq!(site.body, id);
            self.system.get_mut(id).unwrap().settle(grid, site, 3, 6);
            println!(
                "landed body={} cell={} tick={}",
                id.frame().local,
                site.index,
                frames.time().tick
            );
        }
        eye
    }

    fn step(&mut self, world: &World, now: GameTime) {
        advance(&mut self.system, now);
        let frames = frames(now, self.bodies);
        let [a, b] = self.bodies;
        let mut players = world.query::<&mut AnimationPlayer>();
        let player = players.get_mut(self.ship).unwrap();
        if now.tick == DEPART {
            assert!(self.system.get(a).unwrap().unlocked());
            self.system
                .schedule(a, ARRIVE + 60, Event::Deliver)
                .unwrap();
            self.system.switch_to(b, now).unwrap();
            self.landing = Landing::default();
            let close = camera(a, 27.);
            let lift = pose(a, DVec3::new(0., 5., 30.));
            let orbit = camera(b, 50.);
            player
                .play_shots(
                    [
                        Shot {
                            clip: 0,
                            from: close,
                            to: close,
                        },
                        Shot {
                            clip: 1,
                            from: close,
                            to: lift,
                        },
                        Shot {
                            clip: 2,
                            from: camera(b, 61.),
                            to: orbit,
                        },
                    ],
                    now,
                )
                .unwrap();
            println!("destination={} unlocked tick={}", b.frame().local, now.tick);
        }
        let shot = player.update_shots(&frames).unwrap();
        let mut flying = false;
        let eye = match shot {
            Some(sample) if sample.handoff => {
                self.handoffs += 1;
                assert_eq!(now.tick, ARRIVE);
                assert_eq!(sample.eye, self.select(&frames, 1, 0));
                println!("orbital handoff tick={}", now.tick);
                sample.eye
            }
            Some(sample) => {
                flying = true;
                sample.eye
            }
            None if now.tick < DEPART => self.select(&frames, 0, now.tick - 1),
            None => self.select(&frames, 1, now.tick - ARRIVE),
        };
        let i = usize::from(eye.frame == b.frame());
        let body = self.bodies[i];
        let camera = RelativeCamera::new(&frames, eye).unwrap();
        *world.query::<&mut Transform>().get_mut(self.ship).unwrap() = if flying {
            camera
                .object(
                    pose(body, DVec3::new(0., 0., if i == 0 { 22. } else { 35. })),
                    Vec3::ONE,
                )
                .unwrap()
        } else {
            hidden()
        };
        self.view.show(
            world,
            &camera,
            body,
            self.system.get(body).unwrap(),
            &self.surfaces[i],
            self.landing.highlight(),
        );
    }
}

pub fn setup(seed: u64) -> Result<(App, MeshRegistry)> {
    let (system, bodies) = system(seed);
    let surfaces = bodies.map(|id| system.get(id).unwrap().surface(id));
    let mut meshes = MeshRegistry::default();
    let mut app = app();
    let world = app.world_mut();
    let entity = world.spawn_empty();
    world.insert(entity, hidden()).unwrap();
    world.insert(entity, ship(&mut meshes)?).ok().unwrap();
    let view = View::new(world, &mut meshes, 3, 6);
    app.insert_resource(Flight {
        system,
        bodies,
        surfaces,
        landing: Landing::default(),
        view,
        ship: entity,
        handoffs: 0,
        focus_loss: None,
        paused_steps: 0,
    });
    app.add_system(|world, _, step, _| {
        let now = step.game_time();
        let cancelled = step.input().iter().any(|e| e.input == Input::Cancelled);
        let paused = step.is_paused();
        let flight = step.resources_mut().get_mut::<Flight>().unwrap();
        if cancelled && now.tick >= ARRIVE + 29 && !paused {
            flight.focus_loss.get_or_insert(now.tick);
            println!("input cancelled at tick={}", now.tick);
        }
        if paused {
            assert_eq!(flight.system.tick(), now.tick);
            flight.paused_steps += 1;
            if flight.paused_steps.is_multiple_of(25) {
                step.resources_mut().insert(GamePaused(false));
            }
        } else {
            flight.step(world, now);
            if matches!(now.tick, 145 | 400) {
                step.resources_mut().insert(GamePaused(true));
            }
        }
    });
    Ok((app, meshes))
}

fn verify(system: &System, [a, b]: [RuntimeId; 2]) {
    let colony = system.get(a).unwrap();
    assert_eq!(colony.deliveries, 1);
    assert!(colony.built);
    assert_eq!(colony.credits, 50);
    assert_eq!(colony.buildings[0].stock, (system.tick() - 30) / 30 - 1);
    assert_eq!(
        system.get(b).unwrap().buildings[0].stock,
        (system.tick() - (ARRIVE + 29)) / 30
    );
    assert_eq!(system.pending().count(), 0);
}

fn save(sim: &Simulation) -> Vec<u8> {
    let flight = sim.resources().get::<Flight>().unwrap();
    assert_eq!(flight.handoffs, 1);
    assert_eq!(flight.paused_steps, 50);
    assert_eq!(flight.system.active(), flight.bodies[1]);
    verify(&flight.system, flight.bodies);
    sim.checkpoint(VERSION, &flight.system, &flight.bodies)
        .unwrap()
}

pub fn window(seed: u64, path: std::path::PathBuf) -> Result<()> {
    let (app, meshes) = setup(seed)?;
    let checkpoint = std::rc::Rc::new(std::cell::Cell::new(None));
    let completed = checkpoint.clone();
    app.with_exit_condition(move |sim| {
        let tick = sim.game_time().tick;
        if tick < SAVE {
            return false;
        }
        let flight = sim.resources().get::<Flight>().unwrap();
        completed.set(Some(save(sim)));
        println!(
            "checkpoint on B tick={tick} paused_steps={} focus_loss={:?}",
            flight.paused_steps, flight.focus_loss
        );
        true
    })
    .run_scene(meshes, crate::CLEAR)?;
    let bytes = checkpoint.take().ok_or("window closed before checkpoint")?;
    use std::io::Write;
    std::fs::File::create_new(path)?.write_all(&bytes)?;
    Ok(())
}

fn continuous(seed: u64, tick: u64) -> Result<Simulation> {
    let mut sim = setup(seed)?.0.into_simulation();
    while sim.game_time().tick < tick {
        sim.advance(STEP);
    }
    Ok(sim)
}

pub fn compare(seed: u64, bytes: &[u8]) -> Result<()> {
    let mut sim = app().into_simulation();
    let (mut restored, mut ids) = system(seed);
    let expected = ids;
    sim.restore_checkpoint(bytes, VERSION, &mut restored, &mut ids, |world, bodies| {
        if *bodies != expected
            || world.active() != bodies[1]
            || !(SAVE..SAVE + 8).contains(&world.tick())
        {
            return Err(std::io::Error::other("wrong run or save boundary"));
        }
        Ok(())
    })?;
    let tick = sim.game_time().tick;
    let mut reference = continuous(seed, tick)?;
    assert_eq!(sim.checkpoint(VERSION, &restored, &ids)?, save(&reference));
    let a = ids[0];
    restored.switch_to(a, sim.game_time())?;
    let surface = restored.get(a).unwrap().surface(a);
    for building in &restored.get(a).unwrap().buildings {
        let cells = building.cells.map(|index| CellId { body: a, index });
        let owner = surface.occupant(cells[0]).unwrap();
        assert_eq!(surface.footprint(owner), Some(cells.as_slice()));
    }
    for _ in 0..100 {
        sim.advance(STEP);
        advance(&mut restored, sim.game_time());
        reference.advance(STEP);
    }
    verify(&restored, ids);
    let other = &reference.resources().get::<Flight>().unwrap().system;
    for id in ids {
        assert_eq!(restored.get(id), other.get(id));
    }
    let colony = restored.get(a).unwrap();
    println!(
        "verified seed={seed} saved={tick} returned=A tick={} stock={} deliveries={} built={} credits={}",
        restored.tick(),
        colony.buildings[0].stock,
        colony.deliveries,
        colony.built,
        colony.credits
    );
    Ok(())
}

pub fn headless(seed: u64) -> Result<()> {
    compare(seed, &save(&continuous(seed, SAVE)?))
}
