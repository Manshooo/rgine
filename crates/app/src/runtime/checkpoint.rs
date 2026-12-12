use std::io::{self, ErrorKind};
use std::time::Duration;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{Regions, RuntimeId, RuntimeObjects};
use crate::{GamePaused, GameTime, Simulation};

// Read the two versions before asking the game to deserialize its payload.
const FORMAT: &[u8] = b"rgine-regions-v1\n";

#[derive(Serialize, Deserialize)]
struct Snapshot<R, E, P> {
    step: Duration,
    tick: u64,
    paused: bool,
    root: u64,
    last: u64,
    active: RuntimeId,
    regions: Vec<(RuntimeId, R)>,
    pending: Vec<(u64, RuntimeId, E)>,
    shared: P,
}

fn invalid(reason: impl std::fmt::Display) -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        format!("invalid runtime checkpoint: {reason}"),
    )
}

impl Simulation {
    /// Capture a synchronized world between advances. The game chooses a schema
    /// version for its regions, events and shared payload. Store the returned
    /// bytes with [`crate::game_files::GameFiles::write_slot`] or another backend.
    pub fn checkpoint<R: Serialize, E: Serialize, P: Serialize>(
        &self,
        version: u32,
        regions: &Regions<R, E>,
        shared: &P,
    ) -> io::Result<Vec<u8>> {
        if regions.tick != self.game_time().tick || regions.dispatching {
            return Err(invalid("finish advancing all regions before saving"));
        }
        let snapshot = Snapshot {
            step: self.tick_duration(),
            tick: regions.tick,
            paused: self.resources().get::<GamePaused>().is_some_and(|p| p.0),
            root: regions.objects.root,
            last: regions.objects.last,
            active: regions.active,
            regions: regions.iter().collect(),
            pending: regions.pending().collect(),
            shared,
        };
        let mut bytes = FORMAT.to_vec();
        bytes.extend(format!("{version}\n").as_bytes());
        bytes.extend(ron::to_string(&snapshot).map_err(invalid)?.as_bytes());
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// Validate a complete candidate before replacing the clock and game state.
    /// Check game-specific references, reservations and invariants in `validate`.
    /// On error the live simulation, regions and shared payload are untouched.
    /// Rebuild disposable views after success. Input/replay indices stay local
    /// to this process and no wall time accrues while the game is closed.
    pub fn restore_checkpoint<R: DeserializeOwned, E: DeserializeOwned, P: DeserializeOwned>(
        &mut self,
        bytes: &[u8],
        version: u32,
        regions: &mut Regions<R, E>,
        shared: &mut P,
        validate: impl FnOnce(&Regions<R, E>, &P) -> io::Result<()>,
    ) -> io::Result<()> {
        let body = bytes
            .strip_prefix(FORMAT)
            .ok_or_else(|| invalid("unknown format or engine version"))?
            .strip_prefix(format!("{version}\n").as_bytes())
            .ok_or_else(|| invalid("missing or incompatible game version"))?;
        let saved: Snapshot<R, E, P> = ron::de::from_bytes(body).map_err(invalid)?;
        if saved.step != self.tick_duration() {
            return Err(invalid("different fixed step"));
        }
        // One exact duration per tick. Reject a clock that cannot advance again.
        let nanos = saved
            .step
            .as_nanos()
            .checked_mul(u128::from(saved.tick))
            .filter(|&n| n <= Duration::MAX.as_nanos() - saved.step.as_nanos())
            .filter(|_| saved.tick != u64::MAX)
            .ok_or_else(|| invalid("game time overflow"))?;
        let time = GameTime {
            tick: saved.tick,
            elapsed: Duration::new(
                (nanos / 1_000_000_000) as u64,
                (nanos % 1_000_000_000) as u32,
            ),
        };
        let mut objects = RuntimeObjects::new(saved.root);
        objects.last = saved.last;
        for (id, region) in saved.regions {
            if id.root != saved.root
                || id.serial == 0
                || id.serial > saved.last
                || objects.records.insert(id, region).is_some()
            {
                return Err(invalid("invalid or duplicate region ID"));
            }
        }
        if objects.get(saved.active).is_none() || saved.last == u64::MAX {
            return Err(invalid("unknown active body or exhausted IDs"));
        }
        let mut candidate = Regions {
            objects,
            active: saved.active,
            tick: saved.tick,
            pending: Default::default(),
            dispatching: false,
        };
        for (tick, id, event) in saved.pending {
            candidate.schedule(id, tick, event).map_err(invalid)?;
        }
        validate(&candidate, &saved.shared).map_err(invalid)?;
        self.restore_time(time, saved.paused)?;
        *regions = candidate;
        *shared = saved.shared;
        Ok(())
    }
}
