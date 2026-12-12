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
fn handoffs_and_restarts_preserve_event_order_across_interval_boundaries() {
    let run = |steps: &[u32], restart: Option<u64>| {
        let step = Duration::from_nanos(16_666_667);
        let mut sim = App::new().into_simulation();
        let mut regions = Regions::new(42, Tank(12));
        let a = regions.active();
        let b = regions.add(Tank(20));
        regions.schedule(a, 4, 1).unwrap();
        let mut history = Vec::new();
        for &count in steps {
            sim.advance(step * count);
            let now = sim.game_time();
            regions
                .advance_to(now, |world, id, event| {
                    history.push((world.tick(), id, event));
                    if event == 1 {
                        world.schedule(id, world.tick() + 3, 2).unwrap();
                    }
                })
                .unwrap();
            let target = if (2..8).contains(&now.tick) { b } else { a };
            regions.switch_to(target, now).unwrap();
            if restart == Some(now.tick) {
                let bytes = sim.checkpoint(1, &regions, &history).unwrap();
                sim = App::new().into_simulation();
                regions = Regions::new(99, Tank(0));
                history.clear();
                sim.restore_checkpoint(&bytes, 1, &mut regions, &mut history, |_, _| Ok(()))
                    .unwrap();
                assert_eq!(sim.game_time(), now);
                assert_eq!(regions.active(), target);
            }
        }
        assert_eq!(history, [(4, a, 1), (7, a, 2), (12, a, 0)]);
        assert_eq!(regions.get(b).unwrap().0, 8);
        sim.checkpoint(1, &regions, &history).unwrap()
    };
    let expected = run(&[1; 12], None);
    assert_eq!(run(&[2, 6, 4], None), expected);
    for tick in [2, 4, 7, 8, 12] {
        assert_eq!(run(&[2, 2, 3, 1, 4], Some(tick)), expected);
    }
}

#[test]
fn only_a_valid_restore_resets_wall_time_and_applies_pause() {
    let mut source = App::new().into_simulation();
    source.set_paused(true);
    let snapshot = source
        .checkpoint(1, &Regions::<_, u8>::new(42, Tank(7)), &77_u32)
        .unwrap();
    let mut sim = App::new().into_simulation();
    let mut regions = Regions::<_, u8>::new(99, Tank(5));
    let mut shared = 1_u32;
    sim.advance(Duration::from_millis(25));
    regions
        .advance_to(sim.game_time(), |_, _, _| unreachable!())
        .unwrap();
    let original = sim.checkpoint(1, &regions, &shared).unwrap();
    let fraction = sim.interpolation_alpha();
    assert!(fraction > 0.);
    for bytes in [&snapshot[..snapshot.len() / 2], &snapshot] {
        let result = sim.restore_checkpoint(bytes, 1, &mut regions, &mut shared, |_, _| {
            Err(std::io::Error::other("rejected payload"))
        });
        assert!(result.is_err());
        assert_eq!(sim.checkpoint(1, &regions, &shared).unwrap(), original);
        assert_eq!(sim.interpolation_alpha(), fraction);
    }
    sim.restore_checkpoint(&snapshot, 1, &mut regions, &mut shared, |_, _| Ok(()))
        .unwrap();
    assert_eq!(sim.interpolation_alpha(), 0.);
    sim.advance(Duration::from_millis(20));
    assert_eq!(sim.checkpoint(1, &regions, &shared).unwrap(), snapshot);
    sim.set_paused(false);
    sim.advance(Duration::from_millis(17));
    assert_eq!(sim.game_time().tick, 1);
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
