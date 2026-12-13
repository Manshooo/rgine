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
mod iteration;
mod preview;
mod primitive;
mod project;
mod systems;
mod view;

use document::Document;
use hierarchy::Hierarchy;
use iteration::Iteration;
use preview::Preview;
use view::{Layout, View};

fn main() -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some(std::ffi::OsStr::new("--version")) {
        if args.next().is_some_and(|arg| arg != "--format=plain") || args.next().is_some() {
            return Err("usage: engine-editor --version [--format=plain]".into());
        }
        println!("engine-editor {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let startup_check = first.as_ref().is_some_and(|arg| arg == "--startup-check");
    let iteration_check = first.as_ref().is_some_and(|arg| arg == "--iteration-check");
    let initial_path = if iteration_check {
        Some(PathBuf::from(
            args.next()
                .ok_or("--iteration-check requires a project.ron")?,
        ))
    } else {
        first.filter(|_| !startup_check).map(PathBuf::from)
    };
    if args.next().is_some() {
        return Err(
            "usage: engine-editor [project.ron | level.scene.ron | --startup-check | --iteration-check project.ron]".into(),
        );
    }
    engine_core::init_logging();
    let registry = document::registry();
    let mut hierarchy = Hierarchy::new(Document::new(&registry));
    if let Some(path) = initial_path
        && let Err(error) = hierarchy.document.open(&path)
    {
        if iteration_check {
            return Err(error.into());
        }
        hierarchy.notice = error;
    }
    let iteration = iteration_check
        .then(|| Iteration::new(&mut hierarchy))
        .transpose()?;
    let mut editor = Editor {
        hierarchy,
        preview: Preview::new(),
        view: View::new()?,
        canvas: Canvas::default(),
        window: None,
        surface: None,
        error: None,
        startup_check: startup_check.then_some(started),
        iteration,
    };
    engine_platform::run(&mut editor)?;
    if let Some(error) = editor.error {
        return Err(error);
    }
    if editor.startup_check.is_some() {
        return Err("editor exited before the first frame".into());
    }
    if editor.iteration.is_some() {
        return Err("editor exited before completing the iteration check".into());
    }
    Ok(())
}

struct Editor<'registry> {
    hierarchy: Hierarchy<'registry>,
    preview: Preview,
    view: View,
    canvas: Canvas,
    window: Option<WindowId>,
    surface: Option<Drawable>,
    error: Option<Box<dyn Error>>,
    startup_check: Option<Instant>,
    iteration: Option<Iteration>,
}

impl Editor<'_> {
    fn draw(&mut self) -> Result<DrawOutcome, Box<dyn Error>> {
        let Some(surface) = self.surface.as_mut() else {
            return Ok(DrawOutcome::Idle);
        };
        let Ok(viewport) = surface.canvas_viewport() else {
            return Ok(DrawOutcome::Idle);
        };
        let layout = Layout::new(viewport.logical_size());
        self.preview
            .update(&self.hierarchy.document, viewport.pixel_rect(layout.scene));
        self.preview.show_gesture(self.hierarchy.gizmo.preview());
        self.canvas.clear();
        self.view.draw(
            &self.hierarchy,
            &layout,
            viewport,
            surface.resources(),
            &mut self.canvas,
            &self.preview,
        )?;
        let clear = [0.022, 0.029, 0.042, 1.0];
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
        let mut dirty = self.hierarchy.poll_play();
        if let Some(test) = &self.iteration {
            match test.poll(&self.hierarchy) {
                Ok(true) => {
                    self.iteration = None;
                    commands.exit();
                    return;
                }
                Ok(false) => {}
                Err(error) => {
                    self.error = Some(error.into());
                    commands.exit();
                    return;
                }
            }
        }
        let mut draw = false;
        for event in events {
            match event {
                Event::Window {
                    window: target,
                    event,
                } if *target == window => match event {
                    WindowEvent::CloseRequested => {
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
                        dirty |= self
                            .hierarchy
                            .input(event.input, viewport, &mut self.preview);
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
            if let Some(test) = &mut self.iteration
                && let Err(error) = test.before_draw(&mut self.hierarchy)
            {
                self.error = Some(error.into());
                commands.exit();
                return;
            }
            match self.draw() {
                Ok(DrawOutcome::Presented) if self.startup_check.is_some() => {
                    let elapsed = self.startup_check.take().unwrap().elapsed();
                    println!(
                        "empty-editor-first-frame: {:.3} ms (budget < 3000 ms)",
                        elapsed.as_secs_f64() * 1000.0
                    );
                    if elapsed >= Duration::from_secs(3) {
                        self.error = Some("editor startup exceeded 3 seconds".into());
                    }
                    commands.exit();
                }
                Ok(DrawOutcome::Presented) if self.iteration.is_some() => {
                    let test = self.iteration.as_mut().unwrap();
                    match test.presented(&mut self.hierarchy, &self.preview) {
                        Ok(true) => commands.request_redraw(&[window]),
                        Ok(false) => {}
                        Err(error) => {
                            self.error = Some(error.into());
                            commands.exit();
                        }
                    }
                }
                Ok(DrawOutcome::Retry) => commands.request_redraw(&[window]),
                Ok(_) => {}
                Err(error) => {
                    self.error = Some(error);
                    commands.exit();
                }
            }
        }
        if dirty && !draw {
            commands.request_redraw(&[window]);
        }
    }
}
