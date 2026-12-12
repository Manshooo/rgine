//! Compare the same camera pass with and without a second populated region.
use std::{cell::RefCell, hint::black_box, rc::Rc, time::Instant};

use engine_app::{
    GameTime,
    capture::CaptureLimit,
    core::glam::DVec3,
    runtime::Region,
    scene::{MeshRegistry, RelativeCamera},
};

use crate::{
    CLEAR, Result, STEP, app,
    colony::{System, advance},
    flight,
    view::{View, camera, frames},
};

const WARM: usize = 100;
const N: usize = 600;

fn summarize(name: &str, mut samples: Vec<u64>) {
    samples.sort_unstable();
    let at = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
    println!(
        "{name} ns n={} p50={} p95={} p99={} max={}",
        samples.len(),
        at(50),
        at(95),
        at(99),
        at(100)
    );
}

fn profile(name: &str, mut run: impl FnMut()) {
    let mut samples = Vec::with_capacity(N);
    for i in 0..WARM + N {
        let start = Instant::now();
        run();
        let elapsed = start.elapsed();
        if i >= WARM {
            samples.push(elapsed.as_nanos() as u64);
        }
    }
    summarize(name, samples);
}

pub fn measure(seed: u64, two: bool) -> Result<()> {
    let (both, ids) = flight::system(seed);
    let mut system = if two {
        both
    } else {
        System::new(
            seed,
            crate::colony::Colony::new(seed, crate::colony::Kind::Temperate),
        )
    };
    let mut grids = Vec::new();
    for &id in ids.iter().take(if two { 2 } else { 1 }) {
        let colony = system.get_mut(id).unwrap();
        let mut grid = colony.surface(id);
        let center = grid.locate(DVec3::Z).unwrap();
        colony.settle(&mut grid, center, 100, 250);
        grids.push(grid);
    }
    let mut meshes = MeshRegistry::default();
    let mut window = app();
    let view = View::new(window.world_mut(), &mut meshes, 32, 32);
    println!(
        "seed={seed} regions={} buildings=100 agents=250 view=32+32+planet",
        grids.len()
    );
    let draw = move |world: &engine_app::ecs::World, system: &System, now: GameTime| {
        let id = system.active();
        let frames = frames(now, ids);
        let camera = RelativeCamera::new(&frames, camera(id, 32.)).unwrap();
        let grid = &grids[usize::from(id == ids[1])];
        view.show(world, &camera, id, system.get(id).unwrap(), grid, None);
    };
    if two {
        // Both grids are resident. Include rebinding all visible ECS poses.
        let now = GameTime::default();
        profile("switch", || {
            let next = ids[usize::from(system.active() == ids[0])];
            system.switch_to(next, now).unwrap();
            draw(window.world_mut(), &system, now);
        });
    }
    assert_eq!(system.active(), ids[0]);
    let mut detailed = system.get(ids[0]).unwrap().clone();
    let mut distant = system.get(ids[1]).cloned();
    let samples = Rc::new(RefCell::new(Vec::with_capacity(N)));
    let costs = samples.clone();
    window.add_game_system(move |world, _, step, _| {
        let now = step.game_time();
        let start = Instant::now();
        advance(&mut system, now);
        let cost = start.elapsed();
        if now.tick > WARM as u64 {
            costs.borrow_mut().push(cost.as_nanos() as u64);
        }
        draw(world, &system, now);
    });
    let mut recorder = app().into_simulation();
    recorder.start_recording();
    for _ in 0..WARM + N {
        recorder.advance(STEP);
    }
    let report = window.run_scene_replay(
        meshes,
        CLEAR,
        recorder.finish_recording().unwrap(),
        WARM,
        CaptureLimit::new(1),
    )?;
    let capture = serde_json::to_value(report.capture)?;
    println!("graphics={}", capture["graphics"]);
    assert_eq!(report.present_intervals_ns.len(), N);
    summarize("present", report.present_intervals_ns);
    summarize("regions", samples.take());
    let mut tick = 0;
    profile("detailed", || {
        tick += 1;
        black_box(&mut detailed).detailed(tick);
    });
    if let Some(mut distant) = distant.take() {
        let mut after = 0;
        profile("interval_50", || {
            black_box(&mut distant).interval(after, after + 50);
            after += 50;
        });
    }
    Ok(())
}
