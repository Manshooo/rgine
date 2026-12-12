use engine_app::GameTime;
use engine_app::core::glam::{DQuat, DVec3};
use engine_app::reference::{FrameId, FrameSnapshot, Pose};
use engine_app::runtime::{RuntimeId, RuntimeObjects};
use engine_app::surface::{
    CellId, Landing, LandingAction, PlacementError, Route, RouteResult, Surface,
};

fn ids<const N: usize>() -> [RuntimeId; N] {
    let mut objects = RuntimeObjects::new(42);
    std::array::from_fn(|_| objects.insert(()))
}

fn equator(surface: &Surface) -> Vec<CellId> {
    let first = surface
        .cells()
        .find(|&id| surface.center(id).unwrap().y == 0.)
        .unwrap();
    let mut ring = vec![first];
    loop {
        let current = *ring.last().unwrap();
        let p = surface.center(current).unwrap();
        let next = surface
            .neighbors(current)
            .find(|&id| {
                let q = surface.center(id).unwrap();
                q.y == 0. && p.cross(q).y > 0.
            })
            .unwrap();
        if next == first {
            return ring;
        }
        assert!(!ring.contains(&next));
        ring.push(next);
    }
}

#[test]
fn reference_grid_is_closed_across_all_twenty_patches() {
    let [body] = ids();
    let s = Surface::generate(body, 42, 200, 160.).unwrap();
    let ring = equator(&s);
    let seams = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .filter(|&(&a, &b)| s.patch(a) != s.patch(b))
        .count();
    assert_eq!((s.cells().len(), ring.len(), seams), (400002, 1000, 10));
    let mut pentagons = 0;
    for cell in s.cells() {
        let mut degree = 0;
        for neighbor in s.neighbors(cell) {
            assert!(s.neighbors(neighbor).any(|other| other == cell));
            degree += 1;
        }
        if degree == 5 {
            pentagons += 1;
        } else {
            assert_eq!(degree, 6);
        }
    }
    assert_eq!(pentagons, 12);
    println!(
        "v{} seed 42: {} cells, {} pentagons, equator {} steps, {} seams",
        Surface::VERSION,
        s.cells().len(),
        pentagons,
        ring.len(),
        seams
    );
}

#[test]
fn confirmation_requires_a_fresh_valid_pick_on_the_focused_body() {
    use LandingAction::*;
    let [a, b, owner] = ids();
    let mut landing = Landing::default();
    for body in [a, b] {
        let mut grid = Surface::generate(body, 42, 12, 10.).unwrap();
        let pick = |angle: f64, ray| {
            let origin = DVec3::new(1e9 + angle, 0., 0.);
            let rotation = DQuat::from_rotation_y(angle);
            let frames =
                FrameSnapshot::new(GameTime::default(), 42, [(body.frame(), origin, rotation)])
                    .unwrap();
            let eye = Pose {
                frame: FrameId::root(42),
                position: origin + rotation * DVec3::Z * 20.,
                orientation: rotation,
            };
            grid.pick(&frames, eye, ray)
        };
        let hit = pick(0., DVec3::NEG_Z);
        let id = hit.unwrap();
        let moved = pick(1.2, DVec3::NEG_Z);
        assert_eq!(hit, moved);
        let miss = pick(1.2, DVec3::X);
        assert_eq!(miss, None);
        assert_eq!(landing.update(&grid, Confirm, hit, |_| true), None);
        assert_eq!(landing.region(), None);
        landing.update(&grid, Focus, hit, |_| true);
        landing.update(&grid, Hover, moved, |_| true);
        landing.update(&grid, Consumed, miss, |_| unreachable!());
        assert_eq!(landing.highlight(), hit);
        assert_eq!(landing.update(&grid, Confirm, miss, |_| true), None);
        let other = grid.neighbors(id).next();
        landing.update(&grid, Hover, hit, |_| true);
        assert_eq!(landing.update(&grid, Confirm, other, |_| true), None);
        landing.update(&grid, Hover, hit, |_| true);
        assert_eq!(landing.update(&grid, Confirm, moved, |_| false), None);
        landing.update(&grid, Hover, hit, |_| true);
        grid.reserve(owner, &[id]).unwrap();
        assert_eq!(landing.update(&grid, Confirm, moved, |_| true), None);
        grid.release(owner);
        landing.update(&grid, Hover, hit, |_| true);
        assert_eq!(landing.update(&grid, Confirm, moved, |_| true), hit);
        landing.update(&grid, Hover, hit, |_| true);
    }
}

#[test]
fn regeneration_reproduces_both_bodies_and_voronoi_edges() {
    let [a, b] = ids();
    assert_eq!(Surface::VERSION, 1);
    assert!(Surface::generate(a, 0, 0, 1.).is_none());
    assert!(Surface::generate(a, 0, 1, f64::NAN).is_none());
    for (body, seed) in [(a, 42), (b, 43)] {
        let s = Surface::generate(body, seed, 8, 10.).unwrap();
        let copy = Surface::generate(body, seed, 8, 10.).unwrap();
        let other = Surface::generate(if body == a { b } else { a }, seed + 1, 8, 10.).unwrap();
        for (cell, foreign) in s.cells().zip(other.cells()) {
            assert_ne!(cell, foreign);
            assert_eq!(cell.index, foreign.index);
            assert!(s.center(foreign).is_none());
            let center = s.center(cell).unwrap();
            assert_eq!(s.locate(center), Some(cell));
            assert_eq!(Some(center), copy.center(cell));
            if center.y.abs() < 9. {
                assert_ne!(center, other.center(foreign).unwrap());
            }
            assert!(s.neighbors(cell).eq(copy.neighbors(cell)));
            let corners = s.corners(cell).unwrap();
            for (i, n) in s.neighbors(cell).enumerate() {
                let shared = s.corners(n).unwrap();
                for v in [corners[i], corners[(i + corners.len() - 1) % corners.len()]] {
                    assert!(shared.iter().any(|&other| v.distance(other) < 1e-10));
                    assert_eq!(s.locate(v.lerp(center, 0.01)), Some(cell));
                }
            }
        }
    }
}

#[test]
fn competing_footprints_have_no_partial_writes() {
    let [body, a, b] = ids();
    let mut surface = Surface::generate(body, 42, 12, 10.).unwrap();
    let ring = equator(&surface);
    let i = ring
        .windows(2)
        .position(|p| surface.patch(p[0]) != surface.patch(p[1]))
        .unwrap();
    let preview = [ring[i], ring[i + 1], ring[i + 2]];
    let competing = [ring[i + 3], ring[i + 4], ring[i + 2]];
    surface.validate(&preview).unwrap();
    surface.validate(&competing).unwrap();
    surface.reserve(a, &preview).unwrap();
    assert_eq!(surface.footprint(a), Some(&preview[..]));
    assert_eq!(
        surface.reserve(b, &competing),
        Err(PlacementError::Occupied(preview[2], a))
    );
    assert!(surface.footprint(b).is_none());
    assert_eq!(
        surface.reserve(a, &competing[..2]),
        Err(PlacementError::AlreadyPlaced(a))
    );
    surface.validate(&competing[..2]).unwrap();
    assert!(surface.release(a));
    assert!(!surface.release(a));
    surface.validate(&preview).unwrap();
    surface.reserve(b, &competing).unwrap();
    assert_eq!(surface.validate(&[]), Err(PlacementError::Empty));
    assert_eq!(
        surface.validate(&[ring[i]; 2]),
        Err(PlacementError::Duplicate(ring[i]))
    );
    let foreign = CellId { body: b, ..ring[i] };
    assert_eq!(
        surface.reserve(a, &[ring[i], foreign]),
        Err(PlacementError::Invalid(foreign))
    );
    assert!(surface.occupant(ring[i]).is_none());
}

#[test]
fn replans_while_between_sites_and_arrives_at_the_exact_work_point() {
    let [body, building, wall] = ids();
    let mut s = Surface::generate(body, 42, 200, 160.).unwrap();
    let mut ring = equator(&s);
    let seam = ring
        .windows(2)
        .position(|p| s.patch(p[0]) != s.patch(p[1]))
        .unwrap();
    ring.rotate_left(seam);
    ring.rotate_right(6);
    let start = ring[0];
    let end = ring[28];
    let path = s.path(start, end).unwrap();
    assert!(
        path.windows(2)
            .any(|pair| s.patch(pair[0]) != s.patch(pair[1]))
    );
    let work = s
        .center(end)
        .unwrap()
        .lerp(s.center(ring[29]).unwrap(), 0.27)
        .normalize()
        * 160.;
    let mut agent = Route::new(&s, s.center(start).unwrap()).unwrap();
    assert_eq!(agent.order(work), None);
    assert_eq!(agent.advance(&s, 0.22), None);
    let before = agent.position();
    s.reserve(wall, &[ring[80]]).unwrap();
    assert_eq!(agent.advance(&s, 0.05), None);
    assert!(agent.position().distance(work) < before.distance(work));
    s.release(wall);
    s.reserve(building, &path[5..8]).unwrap();
    assert_ne!(s.path(start, end).unwrap(), path);
    let mut outcome = None;
    for _ in 0..1000 {
        let before = agent.position();
        outcome = agent.advance(&s, 0.05);
        assert!(agent.position().distance(before) <= 0.050000001);
        assert!((agent.position().length() - 160.).abs() < 1e-10);
        assert!(s.occupant(s.locate(agent.position()).unwrap()).is_none());
        if outcome.is_some() {
            break;
        }
    }
    assert_eq!(outcome, Some(RouteResult::Reached));
    assert!(agent.position().distance(work) < 1e-10);
    assert_eq!(agent.advance(&s, 1.), None);
    agent.order(work);
    assert_eq!(
        agent.order(s.center(start).unwrap()),
        Some(RouteResult::Cancelled)
    );
    assert_eq!(agent.advance(&s, 0.1), None);
    let fence = s.neighbors(start).collect::<Vec<_>>();
    s.reserve(wall, &fence).unwrap();
    assert_eq!(agent.advance(&s, 2.), Some(RouteResult::Unreachable));
    assert_eq!(agent.cancel(), None);
    assert!(s.release(wall));
    agent.order(DVec3::ZERO);
    assert_eq!(agent.advance(&s, 2.), Some(RouteResult::Unreachable));
}
