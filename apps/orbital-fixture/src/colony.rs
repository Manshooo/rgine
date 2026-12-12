//! Small sample rules shared by the packaged run and the timing fixture.
use engine_app::{
    GameTime,
    core::glam::DVec3,
    runtime::{Region, Regions, RuntimeId, RuntimeObjects},
    surface::{CellId, Surface},
};
use serde::{Deserialize, Serialize};

pub const RADIUS: f64 = 20.;
pub type System = Regions<Colony, Event>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Temperate,
    Ice,
    Rock,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Building {
    pub cells: [u32; 3],
    pub stock: u64,
    progress: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worker {
    path: Vec<u32>,
    progress: u64,
    pub trips: u64,
}

impl Worker {
    pub fn position(&self, id: RuntimeId, surface: &Surface) -> DVec3 {
        let last = self.path.len() - 1;
        let distance = self.progress as f64 * last as f64 / 40.;
        let i = distance.floor() as usize;
        let point = |index| {
            let index = if self.trips.is_multiple_of(2) {
                index
            } else {
                last - index
            };
            surface
                .center(CellId {
                    body: id,
                    index: self.path[index],
                })
                .unwrap()
        };
        point(i).lerp(point(i + 1), distance.fract()).normalize() * RADIUS
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Colony {
    pub kind: Kind,
    pub seed: u64,
    pub buildings: Vec<Building>,
    pub workers: Vec<Worker>,
    pub deliveries: u64,
    pub built: bool,
    pub credits: u64,
}

impl Colony {
    pub fn new(seed: u64, kind: Kind) -> Self {
        Self {
            seed,
            kind,
            buildings: vec![],
            workers: vec![],
            deliveries: 0,
            built: false,
            credits: 0,
        }
    }

    /// Recreate disposable topology and reservations from the save.
    pub fn surface(&self, body: RuntimeId) -> Surface {
        let mut grid = Surface::generate(body, self.seed, 36, RADIUS).unwrap();
        let mut owners = RuntimeObjects::new(body.frame().root ^ body.frame().local);
        for building in &self.buildings {
            grid.reserve(
                owners.insert(()),
                &building.cells.map(|index| CellId { body, index }),
            )
            .unwrap();
        }
        grid
    }

    pub fn settle(&mut self, grid: &mut Surface, site: CellId, buildings: usize, workers: usize) {
        let mut owners = RuntimeObjects::new(site.body.frame().root ^ site.body.frame().local);
        let mut cells: Vec<_> = grid.cells().collect();
        let center = grid.center(site).unwrap();
        cells.sort_by_cached_key(|&id| grid.center(id).unwrap().distance_squared(center).to_bits());
        // Pack the nearest free triples first. Route workers on the remaining grid.
        for &cell in &cells {
            if grid.occupant(cell).is_some() {
                continue;
            }
            let mut free = grid
                .neighbors(cell)
                .filter(|&id| grid.occupant(id).is_none());
            let (Some(a), Some(b)) = (free.next(), free.next()) else {
                continue;
            };
            drop(free);
            let footprint = [cell, a, b];
            grid.reserve(owners.insert(()), &footprint).unwrap();
            self.buildings.push(Building {
                cells: footprint.map(|c| c.index),
                progress: 0,
                stock: 0,
            });
            if self.buildings.len() == buildings {
                break;
            }
        }
        assert_eq!(self.buildings.len(), buildings);
        assert_eq!(self.buildings[0].cells[0], site.index);
        for &start in &cells {
            if grid.occupant(start).is_some() {
                continue;
            }
            let Some(goal) = grid
                .neighbors(start)
                .flat_map(|n| grid.neighbors(n))
                .find(|&id| {
                    id != start
                        && grid.occupant(id).is_none()
                        && !grid.neighbors(start).any(|n| n == id)
                })
            else {
                continue;
            };
            let Some(path) = grid.path(start, goal) else {
                continue;
            };
            self.workers.push(Worker {
                path: path.into_iter().map(|c| c.index).collect(),
                progress: 0,
                trips: 0,
            });
            if self.workers.len() == workers {
                break;
            }
        }
        assert_eq!(self.workers.len(), workers);
    }

    pub fn unlocked(&self) -> bool {
        self.buildings.len() >= 2
            && self.buildings[0].stock >= 3
            && self.workers.iter().any(|w| w.trips >= 2)
    }

    fn work(&mut self, ticks: u64) {
        for factory in &mut self.buildings {
            factory.progress += ticks;
            factory.stock += factory.progress / 30;
            factory.progress %= 30;
        }
        for worker in &mut self.workers {
            worker.progress += ticks;
            worker.trips += worker.progress / 40;
            worker.progress %= 40;
        }
    }
}

impl Region<Event> for Colony {
    fn detailed(&mut self, _: u64) {
        self.work(1);
    }
    fn interval(&mut self, after: u64, through: u64) {
        self.work(through - after);
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Event {
    Deliver,
    Build,
    Reward,
}

pub fn advance(system: &mut System, now: GameTime) {
    system
        .advance_to(now, |world, id, event| {
            assert_ne!(world.active(), id);
            let colony = world.get_mut(id).unwrap();
            match event {
                Event::Deliver => {
                    assert_eq!(colony.deliveries, 0);
                    colony.buildings[0].stock -= 1;
                    colony.deliveries += 1;
                    world.schedule(id, world.tick() + 30, Event::Build).unwrap();
                }
                Event::Build => {
                    assert_eq!(colony.deliveries, 1);
                    assert!(!colony.built);
                    colony.built = true;
                    world.schedule(id, world.tick() + 1, Event::Reward).unwrap();
                }
                Event::Reward => {
                    assert!(colony.built);
                    colony.credits += 50;
                }
            }
        })
        .unwrap();
}
