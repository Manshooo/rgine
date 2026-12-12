use std::time::Duration;

use engine_app::{
    App, GameTime,
    runtime::{Region, Regions},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
struct Tank(u64);

impl Region<u8> for Tank {
    fn detailed(&mut self, _: u64) {
        self.0 = self.0.saturating_sub(1);
    }

    fn interval(&mut self, after: u64, through: u64) {
        self.0 = self.0.saturating_sub(through - after);
    }

    fn next_completion(&self, after: u64, through: u64) -> Option<(u64, u8)> {
        (self.0 > 0 && self.0 <= through - after).then(|| (after + self.0, 0))
    }
}

#[test]
fn predictions_split_intervals_and_invalidate_later_forecasts() {
    let mut sim = App::new().into_simulation();
    let mut regions = Regions::new(42, Tank(6));
    let a = regions.active();
    let b = regions.add(Tank(2));
    regions.schedule(b, 4, 1).unwrap();
    regions.schedule(a, 4, 2).unwrap();
    sim.advance(Duration::from_secs(1));
    let now = sim.game_time();
    assert_eq!(now.tick, 8); // catch-up cap
    assert!(regions.switch_to(b, now).is_err());
    assert!(sim.checkpoint(1, &regions, &()).is_err());

    let mut seen = Vec::new();
    regions
        .advance_to(now, |world, id, event| {
            let tick = world.tick();
            seen.push((tick, id, event));
            if tick == 2 {
                world.get_mut(a).unwrap().0 = 2;
                world.schedule(b, 4, 3).unwrap();
            }
            assert!(world.schedule(a, tick, 9).is_err());
            assert!(world.advance_to(now, |_, _, _| unreachable!()).is_err());
            assert!(world.switch_to(a, now).is_err());
        })
        .unwrap();
    assert_eq!(
        seen,
        [(2, b, 0), (4, b, 1), (4, a, 2), (4, b, 3), (4, a, 0)]
    );
    regions.advance_to(now, |_, _, _| unreachable!()).unwrap();
    assert!(
        regions
            .advance_to(GameTime::default(), |_, _, _| unreachable!())
            .is_err()
    );
    let other = Regions::<_, u8>::new(43, Tank(1)).active();
    assert!(regions.switch_to(other, now).is_err());
    assert!(regions.schedule(other, 10, 5).is_err());
}

#[test]
fn version_one_round_trip_keeps_ties_and_validates_ids_before_swap() {
    let mut sim = App::new().into_simulation();
    let mut regions = Regions::<Tank, u8>::new(10, Tank(1));
    let mut shared = 0_u32;
    let initial = sim.checkpoint(1, &regions, &shared).unwrap();
    let fixture = include_bytes!("fixtures/regions-v1.save");
    let load = |sim: &mut engine_app::Simulation,
                regions: &mut Regions<Tank, u8>,
                shared: &mut u32,
                bytes: &[u8],
                version| {
        sim.restore_checkpoint(bytes, version, regions, shared, |_, _| Ok(()))
    };
    assert!(load(&mut sim, &mut regions, &mut shared, fixture, 2).is_err());
    let text = std::str::from_utf8(fixture).unwrap();
    for (from, to) in [
        ("rgine-regions-v1", "rgine-regions-v2"),
        ("16666667", "10000000"),
        ("active:(root:42,serial:2)", "active:(root:42,serial:3)"),
        ("last:2", "last:1"),
        ("serial:2),(0)", "serial:1),(0)"),
        ("(4,(root:42", "(1,(root:42"),
        ("(4,(root:42", "(4,(root:99"),
        ("tick:1", "tick:18446744073709551615"),
    ] {
        let broken = text.replacen(from, to, 1);
        assert_ne!(broken, text);
        assert!(load(&mut sim, &mut regions, &mut shared, broken.as_bytes(), 1).is_err());
        assert_eq!(sim.checkpoint(1, &regions, &shared).unwrap(), initial);
    }
    load(&mut sim, &mut regions, &mut shared, fixture, 1).unwrap();
    assert_eq!(shared, 77);
    assert_eq!(sim.game_time().tick, 1);
    assert_eq!(sim.checkpoint(1, &regions, &shared).unwrap(), fixture);
    assert_eq!(regions.add(Tank(0)).frame().local, 3);
    sim.advance(Duration::from_millis(51));
    let mut events = Vec::new();
    regions
        .advance_to(sim.game_time(), |_, id, e| {
            events.push((id.frame().local, e))
        })
        .unwrap();
    assert_eq!(events, [(2, 5), (1, 3)]);
}
