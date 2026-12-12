use super::*;

#[test]
fn production_matches_detailed_ticks_including_blocked_cycles() {
    for (input, capacity, ticks) in [
        (1_000, 1_000, 6_000),
        (1_000, 1_000, 6_009),
        (13, 1_000, 6_009),
        (1_000, 17, 6_009),
        (0, 0, 6_009),
    ] {
        let mut game = Game::new();
        let Campaign { a, b, .. } = game.campaign;
        for id in [a, b] {
            for robot in &mut game.colonies.get_mut(id).unwrap().robots {
                robot.input = input;
                robot.capacity = capacity;
            }
        }
        let mut reference = game.colonies.get(a).unwrap().robots.clone();
        game.leave();
        assert_eq!(
            game.colonies.get(a).unwrap().robots[0].progress,
            if input == 0 { 0 } else { 65 }
        );
        for id in [a, b, b, a, b] {
            game.view(id);
        }
        game.advance(ticks - LEAVE as u32);
        let distant = game.colonies.get(a).unwrap();
        let detailed = game.colonies.get(b).unwrap();
        for robot in &mut reference {
            for _ in 0..ticks {
                robot.detailed();
            }
        }
        assert_eq!(distant.robots, reference);
        assert_eq!(distant.robots, detailed.robots);
        assert_eq!(distant.robot_steps, 2 * LEAVE);
        assert_eq!(distant.intervals, 1);
        assert_eq!(detailed.robot_steps, 2 * (u64::from(ticks) - LEAVE));
        if ticks == 6_000 {
            assert_eq!(distant.robots.iter().map(|r| r.stock).sum::<u64>(), 660);
        }
        game.view(a);
        game.advance(43);
        assert_eq!(
            game.colonies.get(a).unwrap().robots,
            game.colonies.get(b).unwrap().robots
        );
    }
}

fn finish(game: &mut Game) -> Vec<u8> {
    let Campaign { a, b, .. } = game.campaign;
    game.advance((RETURN - game.colonies.tick()) as u32);
    assert_eq!(game.colonies.active(), b);
    assert_eq!(
        game.campaign.history,
        [
            (DELIVERY, a, Work::Deliver),
            (DELIVERY + BUILD_TIME, a, Work::Build)
        ]
    );
    assert!(game.campaign.objective);
    assert_eq!(game.campaign.credits, 50);
    assert!(game.colonies.pending().next().is_none());
    let colony = game.colonies.get(a).unwrap();
    assert_eq!(
        (colony.reserved, colony.delivered, colony.built),
        (0, 1, true)
    );
    game.view(a);
    game.advance(50);
    validate(&game.colonies, &game.campaign).unwrap();
    game.save().unwrap()
}

#[test]
fn one_interval_subdivisions_and_boundary_handoffs_agree() {
    let mut game = Game::new();
    game.leave();
    let expected = finish(&mut game);
    assert_eq!(game.colonies.get(game.campaign.a).unwrap().intervals, 3);
    for switch in [false, true] {
        let mut game = Game::new();
        game.leave();
        for tick in [
            117,
            DELIVERY - 1,
            DELIVERY,
            DELIVERY + 1,
            DELIVERY + BUILD_TIME,
            RETURN - 13,
        ] {
            game.advance((tick - game.colonies.tick()) as u32);
            if switch && tick == DELIVERY {
                game.view(game.campaign.a);
                game.advance(0);
            }
            if switch && tick == DELIVERY + BUILD_TIME {
                game.view(game.campaign.b);
            }
        }
        assert_eq!(finish(&mut game), expected);
    }
}

#[test]
fn relaunch_in_flight_during_construction_and_after_reward() {
    let mut uninterrupted = Game::new();
    uninterrupted.leave();
    let expected = finish(&mut uninterrupted);
    for tick in [LEAVE + 60 * SECOND, DELIVERY, DELIVERY + BUILD_TIME, RETURN] {
        let mut original = Game::new();
        original.leave();
        original.advance((tick - LEAVE) as u32);
        let bytes = original.save().unwrap();
        drop(original);
        let mut loaded = Game::new();
        loaded.load(&bytes).unwrap();
        assert_eq!(loaded.sim.game_time().tick, tick);
        assert_eq!(loaded.sim.game_time().elapsed, STEP * tick as u32);
        assert_eq!(loaded.save().unwrap(), bytes);
        assert_eq!(finish(&mut loaded), expected);
    }
}

#[test]
fn failed_load_preserves_live_game_including_fractional_wall_time() {
    let mut game = Game::new();
    game.leave();
    game.advance(1_000);
    game.sim.advance(STEP / 2);
    let before = game.save().unwrap();
    let mut broken = Game::new();
    broken.campaign.credits = 50;
    let inconsistent = broken.save().unwrap();
    for bytes in [
        b"unreadable".as_slice(),
        &before[..before.len() / 2],
        &inconsistent,
    ] {
        let err = game.load(bytes).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("checkpoint"));
        assert_eq!(game.save().unwrap(), before);
        assert_eq!(game.sim.interpolation_alpha(), 0.5);
    }
}

#[test]
fn pause_survives_load_and_no_wall_time_leaks_through() {
    let mut game = Game::new();
    game.leave();
    game.sim.set_paused(true);
    let saved = game.save().unwrap();
    let mut resumed = Game::new();
    resumed.sim.advance(STEP / 2);
    resumed.load(&saved).unwrap();
    resumed.advance(1_000);
    assert_eq!(resumed.save().unwrap(), saved);
    assert_eq!(resumed.sim.interpolation_alpha(), 0.0);
    resumed.sim.set_paused(false);
    resumed.advance(1);
    assert_eq!(resumed.colonies.tick(), LEAVE + 1);
}
