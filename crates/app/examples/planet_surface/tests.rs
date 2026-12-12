use super::*;

fn time(seconds: u64) -> GameTime {
    GameTime {
        tick: seconds * 60,
        elapsed: Duration::from_secs(seconds),
    }
}

#[test]
fn moving_targets_reject_stale_previews_misses_and_hud_clicks() {
    let mut demo = Demo::new();
    let size = Vec2::new(1280., 720.);
    let center = pointer_ray(size / 2., size);
    let miss = pointer_ray(Vec2::ZERO, size);
    for active in 0..2 {
        demo.orbit(active);
        assert!(demo.landing.highlight().is_none());
        let snapshot = demo.planets[active].snapshot(time(0));
        let seam = demo.planets[active].seam;
        demo.point(&snapshot, miss, LandingAction::Focus);
        assert_eq!(demo.landing.region(), None);
        demo.point(&snapshot, center, LandingAction::Focus);
        assert_eq!(demo.landing.region(), Some(seam));
        demo.zoom = 1.;

        // Move and spin the body after each camera update.
        let moved = demo.planets[active].snapshot(time(5));
        demo.point(&moved, center, LandingAction::Hover);
        demo.point(&moved, DVec3::Z, LandingAction::Consumed);
        assert_eq!(demo.landing.highlight(), Some(seam));
        assert_eq!(demo.landing.region(), Some(seam));
        demo.point(&moved, DVec3::Z, LandingAction::Confirm);
        assert_eq!(demo.landing.highlight(), None);
        demo.point(&moved, center, LandingAction::Hover);
        let offset = pointer_ray(size / 2. + Vec2::X * 64., size);
        demo.point(&moved, offset, LandingAction::Confirm);
        assert_ne!(demo.landing.highlight(), Some(seam));
        let p = &demo.planets[active];
        assert!(p.grid.footprint(p.marker).is_none());

        demo.point(&moved, center, LandingAction::Hover);
        let p = &mut demo.planets[active];
        let cells = p.preview(seam);
        assert!(
            cells
                .iter()
                .any(|&id| p.grid.patch(id) != p.grid.patch(seam))
        );
        p.grid.reserve(p.body, &cells[1..2]).unwrap();
        demo.point(&moved, center, LandingAction::Confirm);
        let p = &mut demo.planets[active];
        assert!(p.grid.footprint(p.marker).is_none());
        assert!(p.grid.release(p.body));

        demo.point(&moved, center, LandingAction::Hover);
        let later = demo.planets[active].snapshot(time(13));
        demo.point(&later, center, LandingAction::Confirm);
        let p = &demo.planets[active];
        assert_eq!(p.grid.footprint(p.marker), Some(&cells[..]));
    }
    demo.orbit(0);
    let p = &demo.planets[0];
    assert_eq!(p.grid.footprint(p.marker).unwrap()[0], p.seam);
}
