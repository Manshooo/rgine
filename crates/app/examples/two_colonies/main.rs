//! Headless handoff, distant work and save slots. See ADR 0051.

use std::{env, io, num::NonZeroU32, path::Path, time::Duration};

use engine_app::{
    App, FixedStep, Simulation,
    game_files::GameFiles,
    runtime::{Region, Regions, RuntimeId},
};
use serde::{Deserialize, Serialize};

const SECOND: u64 = 100;
const STEP: Duration = Duration::from_millis(10);
const LEAVE: u64 = 13;
const RETURN: u64 = LEAVE + 600 * SECOND;
const DELIVERY: u64 = 120 * SECOND;
const BUILD_TIME: u64 = 180 * SECOND;
const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Producer {
    rate: u64,
    input: u64,
    capacity: u64,
    stock: u64,
    progress: u64,
}

impl Producer {
    fn new(rate: u64) -> Self {
        Self {
            rate,
            input: 100_000,
            capacity: 100_000,
            stock: 0,
            progress: 0,
        }
    }

    fn detailed(&mut self) {
        if self.input == 0 || self.stock == self.capacity {
            return;
        }
        self.progress += self.rate;
        if self.progress >= SECOND {
            self.progress -= SECOND;
            self.stock += 1;
            self.input -= 1;
        }
    }

    fn interval(&mut self, ticks: u64) {
        let limit = self.input.min(self.capacity - self.stock);
        if limit == 0 {
            return;
        }
        let progress = self.progress + self.rate * ticks;
        let produced = (progress / SECOND).min(limit);
        // If blocked, stop on the exact tick the last unit was made.
        let used = if produced == limit {
            (produced * SECOND - self.progress).div_ceil(self.rate)
        } else {
            ticks
        };
        self.progress += used * self.rate;
        self.progress -= produced * SECOND;
        self.stock += produced;
        self.input -= produced;
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Colony {
    robots: [Producer; 2],
    reserved: u64,
    delivered: u64,
    built: bool,
    #[serde(skip)]
    robot_steps: u64,
    #[serde(skip)]
    intervals: u64,
}

impl Default for Colony {
    fn default() -> Self {
        Self {
            robots: [Producer::new(5), Producer::new(6)],
            reserved: 0,
            delivered: 0,
            built: false,
            robot_steps: 0,
            intervals: 0,
        }
    }
}

impl Region<Work> for Colony {
    fn detailed(&mut self, _: u64) {
        for robot in &mut self.robots {
            self.robot_steps += 1;
            robot.detailed();
        }
    }

    fn interval(&mut self, after: u64, through: u64) {
        self.intervals += 1;
        for robot in &mut self.robots {
            robot.interval(through - after);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Work {
    Deliver,
    Build,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Campaign {
    a: RuntimeId,
    b: RuntimeId,
    history: Vec<(u64, RuntimeId, Work)>,
    objective: bool,
    credits: u64,
}

struct Game {
    sim: Simulation,
    colonies: Regions<Colony, Work>,
    campaign: Campaign,
}

impl Game {
    fn new() -> Self {
        let sim = App::new()
            .with_fixed_step(FixedStep::new(STEP, NonZeroU32::MAX))
            .into_simulation();
        let mut colonies = Regions::new(
            1,
            Colony {
                reserved: 1,
                ..Colony::default()
            },
        );
        let a = colonies.active();
        let b = colonies.add(Colony::default());
        colonies.schedule(a, DELIVERY, Work::Deliver).unwrap();
        Self {
            sim,
            colonies,
            campaign: Campaign {
                a,
                b,
                history: Vec::new(),
                objective: false,
                credits: 0,
            },
        }
    }

    fn advance(&mut self, ticks: u32) {
        self.sim.advance(STEP * ticks);
        let campaign = &mut self.campaign;
        self.colonies
            .advance_to(self.sim.game_time(), |regions, id, work| {
                let tick = regions.tick();
                campaign.history.push((tick, id, work));
                let colony = regions.get_mut(id).unwrap();
                match work {
                    Work::Deliver => {
                        colony.reserved -= 1;
                        colony.delivered += 1;
                        regions
                            .schedule(id, tick + BUILD_TIME, Work::Build)
                            .unwrap();
                    }
                    Work::Build => {
                        colony.built = true;
                        campaign.objective = true;
                        campaign.credits += 50;
                    }
                }
            })
            .unwrap();
    }

    fn view(&mut self, id: RuntimeId) {
        self.colonies.switch_to(id, self.sim.game_time()).unwrap();
    }

    fn leave(&mut self) {
        self.advance(LEAVE as u32);
        self.view(self.campaign.b);
    }

    fn save(&self) -> io::Result<Vec<u8>> {
        self.sim.checkpoint(VERSION, &self.colonies, &self.campaign)
    }

    fn load(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.sim.restore_checkpoint(
            bytes,
            VERSION,
            &mut self.colonies,
            &mut self.campaign,
            validate,
        )
    }
}

fn validate(regions: &Regions<Colony, Work>, game: &Campaign) -> io::Result<()> {
    let bad = || io::Error::other("inconsistent two-colony state");
    let a = regions.get(game.a).ok_or_else(bad)?;
    let b = regions.get(game.b).ok_or_else(bad)?;
    if game.a == game.b
        || regions.iter().count() != 2
        || b.reserved != 0
        || b.delivered != 0
        || b.built
    {
        return Err(bad());
    }
    for colony in [a, b] {
        for (robot, rate) in colony.robots.iter().zip([5, 6]) {
            if robot.rate != rate
                || robot.progress >= SECOND
                || robot.stock > robot.capacity
                || robot.capacity > 100_000
                || robot.input > 100_000
            {
                return Err(bad());
            }
        }
    }
    // Exactly one copy of each job, either in the queue or in the ledger.
    let delivered = regions.tick() >= DELIVERY;
    let built = regions.tick() >= DELIVERY + BUILD_TIME;
    let mut history = Vec::new();
    let mut pending = Vec::new();
    for job in [
        (DELIVERY, game.a, Work::Deliver),
        (DELIVERY + BUILD_TIME, game.a, Work::Build),
    ] {
        if job.0 <= regions.tick() {
            history.push(job);
        } else {
            pending.push(job);
            break;
        }
    }
    if a.reserved != u64::from(!delivered)
        || a.delivered != u64::from(delivered)
        || a.built != built
        || game.objective != built
        || game.credits != 50 * u64::from(built)
        || game.history != history
        || !regions
            .pending()
            .map(|(tick, id, &job)| (tick, id, job))
            .eq(pending)
    {
        return Err(bad());
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let mut game = Game::new();
    let files = GameFiles::new(env::current_dir()?, Some("rgine-two-colonies".into()));
    let slot = Path::new("away.save");
    match env::args().nth(1).as_deref() {
        Some("save") => {
            game.leave();
            game.advance(60 * SECOND as u32);
            files.write_slot(slot, &game.save()?)?;
            println!(
                "Saved on B at tick {} with cargo in flight",
                game.colonies.tick()
            );
            return Ok(());
        }
        Some("resume") => {
            game.load(&files.read_slot(slot)?)?;
            println!("Resumed at tick {}", game.colonies.tick());
        }
        None => game.leave(),
        _ => return Err(io::Error::other("usage: two_colonies [save|resume]")),
    }
    game.advance(RETURN.saturating_sub(game.colonies.tick()) as u32);
    validate(&game.colonies, &game.campaign)?;
    let a = game.campaign.a;
    println!(
        "Before returning to A at tick {}: {:?}, credits={}, interval updates={}",
        game.colonies.tick(),
        game.campaign.history,
        game.campaign.credits,
        game.colonies.get(a).unwrap().intervals
    );
    game.view(a);
    Ok(())
}

#[cfg(test)]
mod tests;
