#![forbid(unsafe_code)]

mod colony;
mod cost;
mod flight;
#[cfg(test)]
mod tests;
mod view;

use std::{path::PathBuf, time::Duration};

use engine_app::{
    App, FixedStep,
    platform::WindowDesc,
    scene::{AnimationPlayer, MeshRegistry},
};
use engine_asset::gltf_prop::AnimatedProp;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const STEP: Duration = Duration::from_millis(20);
const CLEAR: [f64; 4] = [0.005, 0.012, 0.03, 1.];

fn app() -> App {
    App::new()
        .with_fixed_step(FixedStep::new(STEP, 8.try_into().unwrap()))
        .with_window(WindowDesc::new("rgine orbital fixture").with_size(1280, 720))
}

fn ship(meshes: &mut MeshRegistry) -> Result<AnimationPlayer> {
    #[cfg(packaged)]
    let path = std::env::current_exe()?.with_file_name("ship.gltf");
    #[cfg(not(packaged))]
    let path = PathBuf::from(env!("OUT_DIR")).join("ship.gltf");
    Ok(AnimationPlayer::new(AnimatedProp::open(&path)?, meshes)?)
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mode = args
        .next()
        .ok_or("expected headless, window, resume, one or two")?;
    let seed: u64 = args.next().ok_or("expected seed")?.parse()?;
    match mode.as_str() {
        "one" | "two" => cost::measure(seed, mode == "two"),
        "headless" => flight::headless(seed),
        "window" => flight::window(
            seed,
            PathBuf::from(args.next().ok_or("expected new save path")?),
        ),
        "resume" => flight::compare(
            seed,
            &std::fs::read(args.next().ok_or("expected save path")?)?,
        ),
        _ => Err("unknown mode".into()),
    }
}

#[test]
fn round_trip() -> Result<()> {
    for seed in [42, 711] {
        flight::headless(seed)?;
    }
    Ok(())
}
