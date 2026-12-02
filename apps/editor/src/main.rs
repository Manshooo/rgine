#![forbid(unsafe_code)]

use std::{
    error::Error,
    path::PathBuf,
    time::{Duration, Instant},
};

use engine_platform::{
    Commands, Event, PlatformApp, SurfaceEvent, WindowDesc, WindowEvent, WindowId,
};
use engine_render::{DrawOutcome, Drawable, canvas::Canvas};

mod assets;
mod document;
mod gizmo;
mod hierarchy;
mod inspector;
mod play;
mod preview;
mod view;

use document::Document;
use hierarchy::Hierarchy;
use play::PlayWorld;
use preview::Preview;
use view::{Layout, View};

fn main() -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let mut args = std::env::args_os().skip(1);
    const USAGE: &str =
        "usage: engine-editor [level.scene.ron | --startup-check | --play-check level.scene.ron]";
    let (initial_path, verification) = match args.next() {
        Some(arg) if arg == "--startup-check" => (None, Some(Verification::Startup(started))),
        Some(arg) if arg == "--play-check" => (
            Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            Some(Verification::ReadyForPlay),
        ),
        path => (path.map(PathBuf::from), None),
    };
    if args.next().is_some() {
        return Err(USAGE.into());
    }
    engine_core::init_logging();
    let registry = document::registry();
    let mut hierarchy = Hierarchy::new(Document::new(&registry));
    if let Some(path) = initial_path
        && let Err(error) = hierarchy.document.open(&path)
    {
        if verification.is_some() {
            return Err(error.into());
        }
        hierarchy.notice = error;
    }
    let mut editor = Editor {
        hierarchy,
        preview: Preview::new(),
        play: None,
        view: View::new()?,
        canvas: Canvas::default(),
        window: None,
        surface: None,
        error: None,
        verification,
    };
    engine_platform::run(&mut editor)?;
    if let Some(error) = editor.error {
        return Err(error);
    }
    if editor.verification.is_some() {
        return Err("editor exited before presenting the verification frame".into());
    }
    Ok(())
}

struct Editor<'registry> {
    hierarchy: Hierarchy<'registry>,
    preview: Preview,
    play: Option<PlayWorld>,
    view: View,
    canvas: Canvas,
    window: Option<WindowId>,
    surface: Option<Drawable>,
    error: Option<Box<dyn Error>>,
    verification: Option<Verification>,
}

enum Verification {
    Startup(Instant),
    ReadyForPlay,
    Play(Instant),
}

impl Editor<'_> {
    fn enter_play(&mut self) -> Result<(), String> {
        self.play = Some(PlayWorld::new(&self.hierarchy.document)?);
        Ok(())
    }

    fn presented(&mut self, commands: &mut Commands, window: WindowId) {
        let (started, budget, label) = match self.verification.take() {
            Some(Verification::Startup(started)) => (started, 3, "empty editor startup"),
            Some(Verification::Play(started)) => (started, 2, "entering Play"),
            Some(Verification::ReadyForPlay) => {
                let started = Instant::now();
                match self.enter_play() {
                    Ok(()) => {
                        self.verification = Some(Verification::Play(started));
                        commands.request_redraw(&[window]);
                    }
                    Err(error) => {
                        self.error = Some(error.into());
                        commands.exit();
                    }
                }
                return;
            }
            None => {
                if self.play.is_some() {
                    commands.request_redraw(&[window]);
                }
                return;
            }
        };
        let elapsed = started.elapsed();
        println!("{label} to first presented frame: {elapsed:?}");
        if elapsed >= Duration::from_secs(budget) {
            self.error = Some(format!("{label} exceeded {budget} seconds").into());
        }
        commands.exit();
    }

    fn draw(&mut self) -> Result<DrawOutcome, Box<dyn Error>> {
        let Some(surface) = self.surface.as_mut() else {
            return Ok(DrawOutcome::Idle);
        };
        let Ok(viewport) = surface.canvas_viewport() else {
            return Ok(DrawOutcome::Idle);
        };
        let layout = Layout::new(viewport.logical_size());
        let clear = [0.022, 0.029, 0.042, 1.0];
        self.canvas.clear();
        if let Some(play) = &mut self.play {
            play.advance();
            self.view.draw_play(
                &layout,
                viewport,
                surface.resources(),
                &mut self.canvas,
                play.game.coins(),
            )?;
            return Ok(surface.draw_scene_in_region(
                clear,
                &play.game.meshes,
                &play.scene,
                layout.play_scene,
                &self.canvas,
            )?);
        }
        self.preview
            .update(&self.hierarchy.document, viewport.pixel_rect(layout.scene));
        self.preview.show_gesture(self.hierarchy.gizmo.preview());
        self.view.draw(
            &self.hierarchy,
            &layout,
            viewport,
            surface.resources(),
            &mut self.canvas,
            &self.preview,
        )?;
        if self.preview.scene.camera.is_none() {
            return Ok(surface.draw_with_canvas(clear, &self.canvas)?);
        }
        Ok(surface.draw_scene_in_region(
            clear,
            &self.preview.meshes,
            &self.preview.scene,
            layout.scene,
            &self.canvas,
        )?)
    }
}

impl PlatformApp for &mut Editor<'_> {
    fn surface_event(&mut self, event: SurfaceEvent) {
        match event {
            SurfaceEvent::Available(window, source, size) if Some(window) == self.window => {
                match Drawable::new(source, size) {
                    Ok(mut surface) => {
                        surface.set_skybox_enabled(true);
                        self.surface = Some(surface);
                    }
                    Err(error) => self.error = Some(Box::new(error)),
                }
            }
            SurfaceEvent::Invalidating(window) if Some(window) == self.window => {
                self.surface = None
            }
            _ => {}
        }
    }

    fn update(&mut self, events: &[Event], commands: &mut Commands) {
        if self.error.is_some() {
            commands.exit();
            return;
        }
        if self.window.is_none() && events.contains(&Event::Resumed) {
            let mut ids = Vec::new();
            commands.create_windows(
                &[WindowDesc::new("rgine Editor").with_size(960, 630)],
                &mut ids,
            );
            self.window = ids.first().copied();
            commands.request_redraw(&ids);
        }
        let Some(window) = self.window else { return };
        let text_input = self.hierarchy.accepts_text();
        let mut dirty = false;
        let mut draw = false;
        for event in events {
            match event {
                Event::Window {
                    window: target,
                    event,
                } if *target == window => match event {
                    WindowEvent::CloseRequested => {
                        self.play = None;
                        self.hierarchy.close();
                        dirty = true;
                    }
                    WindowEvent::Destroyed => commands.exit(),
                    WindowEvent::Resized { width, height } => {
                        if let Some(surface) = &mut self.surface {
                            surface.resize([*width, *height]);
                        }
                        dirty = true;
                    }
                    WindowEvent::RedrawRequested => draw = true,
                    WindowEvent::ScaleFactorChanged | WindowEvent::Occluded(false) => dirty = true,
                    _ => {}
                },
                Event::Input(event) if event.window == window => {
                    if let Some(viewport) = self
                        .surface
                        .as_ref()
                        .and_then(|surface| surface.canvas_viewport().ok())
                    {
                        if let Some(play) = &mut self.play {
                            if play.input(*event, viewport) {
                                self.play = None;
                                dirty = true;
                            }
                        } else {
                            dirty |= self
                                .hierarchy
                                .input(event.input, viewport, &mut self.preview);
                            if std::mem::take(&mut self.hierarchy.play_requested)
                                && let Err(error) = self.enter_play()
                            {
                                self.hierarchy.notice = error;
                            }
                        }
                    }
                }
                Event::TextInput {
                    window: target,
                    text,
                } if *target == window => {
                    dirty |= self.hierarchy.text(text);
                }
                _ => {}
            }
        }
        if self.hierarchy.exit {
            commands.exit();
            return;
        }
        if text_input != self.hierarchy.accepts_text() {
            commands.set_text_input(window, self.hierarchy.accepts_text());
        }
        if draw {
            match self.draw() {
                Ok(DrawOutcome::Presented) => self.presented(commands, window),
                Ok(DrawOutcome::Retry) => commands.request_redraw(&[window]),
                Ok(_) => {}
                Err(error) => {
                    self.error = Some(error);
                    commands.exit();
                }
            }
        } else if dirty {
            commands.request_redraw(&[window]);
        }
    }
}
