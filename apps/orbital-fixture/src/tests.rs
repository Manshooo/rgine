use super::*;
use engine_app::{
    GameTime,
    core::glam::{DVec3, Mat4, Quat, Vec3},
    reference::FrameId,
    scene::Shot,
};

fn time(ms: u64) -> GameTime {
    GameTime {
        tick: ms / 20,
        elapsed: Duration::from_millis(ms),
    }
}

fn check(matrix: Mat4, position: Vec3, degrees: f32) {
    let (_, q, p) = matrix.to_scale_rotation_translation();
    assert!(p.abs_diff_eq(position, 1e-5), "{p:?}");
    assert!(q.dot(Quat::from_rotation_z(degrees.to_radians())).abs() > 0.99999);
}

#[test]
fn two_instances_hold_independent_poses_and_finish_once() -> Result<()> {
    let mut first = ship(&mut MeshRegistry::default())?;
    let mut second = first.clone();
    first.play(0, time(0)).unwrap();
    second.play(1, time(0)).unwrap();
    assert!(!first.update(time(500)));
    assert!(!second.update(time(500)));
    // Depth-first import visits the last child (starboard) first.
    check(first.matrices()[1], Vec3::new(1.3, -0.3, 0.), -45.);
    check(first.matrices()[2], Vec3::new(-1.3, -0.3, 0.), 45.);
    let center = Vec3::Y * 3.5;
    check(second.matrices()[0], center, -15.);
    check(
        second.matrices()[1],
        center + Quat::from_rotation_z(-15f32.to_radians()) * Vec3::new(0.6, -0.3, 0.),
        -15.,
    );
    let held = second.matrices().to_vec();
    assert!(first.play(99, time(600)).is_none());
    assert!(first.update(time(1000)));
    assert!(!first.update(time(1020)));
    check(first.matrices()[1], Vec3::new(0.6, -0.3, 0.), 0.);
    assert_eq!(held, second.matrices());
    first.play(1, time(1020)).unwrap();
    assert!(!first.update(time(1520)));
    assert_eq!(first.matrices(), held);
    assert!(second.update(time(2000)));
    check(second.matrices()[0], Vec3::Y * 7., -30.);
    Ok(())
}

#[test]
fn skipped_boundary_and_live_arrival_frame() -> Result<()> {
    let mut player = ship(&mut MeshRegistry::default())?;
    let (_, ids) = flight::system(3);
    let a = view::camera(ids[0], 27.);
    let b = view::camera(ids[1], 50.);
    player
        .play_shots(
            [
                Shot {
                    clip: 0,
                    from: a,
                    to: a,
                },
                Shot {
                    clip: 1,
                    from: a,
                    to: a,
                },
                Shot {
                    clip: 2,
                    from: view::camera(ids[1], 60.),
                    to: b,
                },
            ],
            time(0),
        )
        .unwrap();
    assert!(player.play_shots([], time(0)).is_none());
    let at = |ms| view::frames(time(ms), ids);
    let shot = player.update_shots(&at(2500))?.unwrap();
    assert!(!shot.handoff);
    assert_eq!(shot.eye.position, DVec3::Z * 55.);
    check(player.matrices()[0], Vec3::Y * 1.5, 0.);
    let end = at(3040);
    let eye = player.update_shots(&end)?.unwrap();
    assert!(eye.handoff);
    let root = FrameId::root(3);
    assert_eq!(end.convert(eye.eye, root)?, end.convert(b, root)?);
    assert_ne!(end.convert(eye.eye, root)?, at(0).convert(b, root)?);
    assert!(player.update_shots(&end)?.is_none());
    Ok(())
}

#[test]
fn explicit_pause_holds_clip_camera_and_distant_work() -> Result<()> {
    let mut sim = flight::setup(42)?.0.into_simulation();
    for _ in 0..145 {
        sim.advance(STEP);
    }
    let sample = |sim: &engine_app::Simulation| {
        let mut state = vec![];
        sim.world()
            .query::<&AnimationPlayer>()
            .for_each(|_, p| state.extend_from_slice(p.matrices()));
        sim.world()
            .query::<&engine_app::scene::Transform>()
            .for_each(|_, t| {
                state.push(Mat4::from_rotation_translation(t.rotation, t.translation))
            });
        (sim.game_time(), state)
    };
    let held = sample(&sim);
    for _ in 0..25 {
        sim.advance(STEP);
        assert_eq!(sample(&sim), held);
    }
    sim.advance(STEP);
    assert_ne!(sample(&sim).1, held.1);
    Ok(())
}
