#![forbid(unsafe_code)]

mod assets;
mod audio;
mod game;
mod level;
mod level_data;
mod regression;
mod tuning;
mod ui;

#[cfg(test)]
mod tests;

use game::{Game, Run};
use ui::Overlay;

#[cfg(target_os = "android")]
engine_app::platform::android_entrypoint!(run_android);

#[cfg(target_os = "android")]
fn run_android() {
    if let Err(error) = run() {
        eprintln!("{error}");
    }
}

/// Launches the platformer on the active platform event loop.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    engine_app::core::init_logging();
    let mut mode = Vec::new();
    let mut tuning = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(flag) = args.next() {
        let path = args
            .next()
            .ok_or_else(|| format!("missing path for {}", flag.to_string_lossy()))?;
        if flag == "--tuning" {
            if tuning.replace(std::path::PathBuf::from(path)).is_some() {
                return Err("duplicate --tuning".into());
            }
        } else {
            mode.extend([flag, path]);
        }
    }
    let pak = match mode.as_slice() {
        [] => assets::default_archive()?,
        [flag, path] if flag == "--pak" => engine_asset::pak::Pak::open(path.as_ref())?,
        [flag, path] if flag == "--export-pak" => {
            assets::default_archive()?.save(path.as_ref())?;
            return Ok(());
        }
        #[cfg(feature = "dev-reload")]
        [flag, _] if flag == "--dev" => assets::default_archive()?,
        _ => return Err("usage: platformer-3d [--pak <archive> | --export-pak <archive> | --dev <assets> (dev-reload)] [--tuning <file>]".into()),
    };
    let pak = assets::GameAssets::new(pak)?;
    let verify_route = std::env::var_os("RGINE_VERIFY_PLATFORMER").is_some();
    let Game {
        mut app,
        meshes,
        player,
        interaction,
    } = Game::build(&pak, tuning.as_deref())?;
    let route = verify_route.then(|| {
        let spawn = app
            .world_mut()
            .get::<engine_app::scene::Transform>(player)
            .unwrap()
            .translation;
        regression::Route::new(spawn)
    });
    let app = app.add_plugin(audio::CoinAudio(&pak));
    let mut overlay = Overlay::new(&pak, interaction, cfg!(target_os = "android"))?;
    #[cfg(feature = "dev-reload")]
    let (app, development) = {
        use engine_app::hot_reload::RonReload;
        use std::{ffi::OsStr, path::PathBuf};

        let mut app = app;
        let development = match mode.as_slice() {
            [flag, dir] if flag == OsStr::new("--dev") => {
                let dir = PathBuf::from(dir);
                overlay.watch_hud(&dir)?;
                let path = tuning.clone().unwrap_or_else(|| dir.join("tuning.ron"));
                let (watcher, tuning) = RonReload::load(path.clone(), tuning::Tuning::validate)?;
                app.world_mut().resources_mut().insert(tuning);
                Some((path, watcher))
            }
            _ => None,
        };
        (app, development)
    };
    let progress = route.as_ref().map(|route| route.progress.clone());
    let app = app.with_canvas(move |world, viewport, resources, canvas| {
        let run = world.get::<Run>(player).expect("platformer run");
        overlay.draw(&run, viewport, resources, canvas)?;
        if let Some(progress) = &progress {
            let position = world
                .get::<engine_app::physics::PhysicsPose>(player)
                .unwrap()
                .translation;
            progress
                .borrow_mut()
                .observe(position, &run, overlay.rendered_hud());
        }
        Ok(())
    });
    const CLEAR: [f64; 4] = [0.023, 0.043, 0.080, 1.0];
    if let Some(route) = route {
        let report = app.run_scene_replay(meshes, CLEAR, route.recording, 0, None)?;
        route.progress.borrow().finish(report.presented_frames)?;
        return Ok(());
    }
    #[cfg(feature = "dev-reload")]
    if let Some((path, mut watcher)) = development {
        app.run_scene_with_refresh(meshes, CLEAR, move |world, _| {
            let tuning = world.resources_mut().get_mut::<tuning::Tuning>().unwrap();
            match watcher.poll(tuning) {
                Ok(true) => {
                    eprintln!("platformer: reloaded {}", path.display());
                    true
                }
                Ok(false) => false,
                Err(error) => {
                    eprintln!("platformer: {error}");
                    false
                }
            }
        })?;
        return Ok(());
    }
    app.run_scene(meshes, CLEAR)?;
    Ok(())
}
