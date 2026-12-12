//! winit-backed event loop.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, Ime, WindowEvent as BackendWindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId as BackendWindowId},
};

use super::winit_input;
use crate::{
    Command, Commands, Event, Input, InputEvent, InputTimestamp, PlatformApp, PlatformError,
    SurfaceEvent, SurfaceSource, WindowEvent, WindowId, window::SurfaceHandles,
};

pub(crate) fn run<A: PlatformApp>(app: A) -> Result<(), PlatformError> {
    let mut builder = EventLoop::builder();
    #[cfg(target_os = "android")]
    {
        use winit::platform::android::EventLoopBuilderExtAndroid;
        builder.with_android_app(crate::android_entry::take_app()?);
    }
    let event_loop = builder
        .build()
        .map_err(|error| PlatformError::EventLoop(error.to_string()))?;
    // The contract is that the application is updated once per loop iteration,
    // which is also what a fixed timestep will need. Under the default `Wait`
    // the loop sleeps until the OS sends something, so updates would only
    // happen on input and a command recorded during the last update - `Exit`
    // included - would not be acted on until the next unrelated message
    // arrived. That is observable as a window that stays open after it is
    // closed.
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut driver = Driver::new(app);
    event_loop
        .run_app(&mut driver)
        .map_err(|error| PlatformError::EventLoop(error.to_string()))?;

    match driver.error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Translates between the backend event loop and the [`PlatformApp`] contract.
struct Driver<A> {
    app: A,
    /// Events accumulated since the last `update`, flushed as one batch.
    events: Vec<Event>,
    started: Instant,
    /// Kept across iterations so window handles stay unique for the whole run.
    commands: Commands,
    windows: HashMap<WindowId, Arc<Window>>,
    handles: HashMap<BackendWindowId, WindowId>,
    text_windows: HashSet<WindowId>,
    error: Option<PlatformError>,
}

impl<A: PlatformApp> Driver<A> {
    fn new(app: A) -> Self {
        Self {
            app,
            events: Vec::new(),
            started: Instant::now(),
            commands: Commands::default(),
            windows: HashMap::new(),
            handles: HashMap::new(),
            text_windows: HashSet::new(),
            error: None,
        }
    }

    fn create_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        window: WindowId,
        desc: &crate::WindowDesc,
    ) -> Result<(), PlatformError> {
        let attributes = Window::default_attributes()
            .with_title(desc.title.clone())
            .with_inner_size(LogicalSize::new(desc.width, desc.height));
        let created = event_loop
            .create_window(attributes)
            .map_err(|error| PlatformError::WindowCreation(error.to_string()))?;

        let created = Arc::new(created);
        let size = created.inner_size();
        self.app.surface_event(SurfaceEvent::Available(
            window,
            SurfaceSource::new(created.clone(), event_loop.owned_display_handle()),
            [size.width, size.height],
        ));
        self.handles.insert(created.id(), window);
        self.windows.insert(window, created);
        Ok(())
    }

    fn apply(&mut self, event_loop: &ActiveEventLoop, command: Command) {
        match command {
            Command::CreateWindow { window, desc } => {
                if let Err(error) = self.create_window(event_loop, window, &desc) {
                    self.fail(event_loop, error);
                }
            }
            Command::CloseWindow(window) => {
                if let Some(closed) = self.windows.remove(&window) {
                    self.text_windows.remove(&window);
                    self.app.surface_event(SurfaceEvent::Invalidating(window));
                    self.handles.remove(&closed.id());
                    drop(closed);
                    self.events.push(Event::Window {
                        window,
                        event: WindowEvent::Destroyed,
                    });
                }
            }
            Command::RequestRedraw(window) => {
                if let Some(target) = self.windows.get(&window) {
                    target.request_redraw();
                }
            }
            Command::SetTextInput(window, enabled) => {
                if let Some(target) = self.windows.get(&window) {
                    target.set_ime_allowed(enabled);
                    if enabled {
                        self.text_windows.insert(window);
                    } else {
                        self.text_windows.remove(&window);
                    }
                }
            }
            Command::Exit => event_loop.exit(),
        }
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: PlatformError) {
        if self.error.is_none() {
            self.error = Some(error);
        }
        event_loop.exit();
    }
}

impl<A: PlatformApp> ApplicationHandler for Driver<A> {
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {
        self.events.push(Event::Resumed);
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        let timestamp = InputTimestamp::Received(self.started.elapsed());
        let mut windows: Vec<_> = self.windows.keys().copied().collect();
        windows.sort_unstable();
        for window in windows {
            self.events.push(Event::Input(InputEvent {
                window,
                timestamp,
                input: Input::Cancelled,
            }));
            self.app.surface_event(SurfaceEvent::Invalidating(window));
        }
        self.events.push(Event::Suspended);
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        for &window in self.windows.keys() {
            self.app.surface_event(SurfaceEvent::Invalidating(window));
        }
    }

    fn window_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        window_id: BackendWindowId,
        event: BackendWindowEvent,
    ) {
        let received = self.started.elapsed();
        // A window closed by command is unmapped before the backend reports its
        // destruction, so events for it are dropped here instead of reaching the
        // application through a stale handle.
        let Some(&window) = self.handles.get(&window_id) else {
            return;
        };

        let event = match event {
            BackendWindowEvent::CloseRequested => WindowEvent::CloseRequested,
            BackendWindowEvent::RedrawRequested => WindowEvent::RedrawRequested,
            BackendWindowEvent::Occluded(occluded) => WindowEvent::Occluded(occluded),
            BackendWindowEvent::Resized(size) => WindowEvent::Resized {
                width: size.width,
                height: size.height,
            },
            BackendWindowEvent::ScaleFactorChanged { .. } => WindowEvent::ScaleFactorChanged,
            BackendWindowEvent::Destroyed => {
                self.app.surface_event(SurfaceEvent::Invalidating(window));
                self.handles.remove(&window_id);
                self.windows.remove(&window);
                self.text_windows.remove(&window);
                WindowEvent::Destroyed
            }
            input => {
                if self.text_windows.contains(&window) {
                    let committed = match &input {
                        BackendWindowEvent::Ime(Ime::Commit(text)) => Some(text.as_str()),
                        BackendWindowEvent::KeyboardInput {
                            event,
                            is_synthetic: false,
                            ..
                        } if event.state == ElementState::Pressed => event.text.as_deref(),
                        _ => None,
                    };
                    if let Some(committed) = committed {
                        let text: String = committed.chars().filter(|c| !c.is_control()).collect();
                        if !text.is_empty() {
                            self.events.push(Event::TextInput { window, text });
                        }
                    }
                }
                if let Some(input) = winit_input::translate(input) {
                    self.events.push(Event::Input(InputEvent {
                        window,
                        timestamp: InputTimestamp::Received(received),
                        input,
                    }));
                }
                return;
            }
        };

        self.events.push(Event::Window { window, event });
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.error.is_some() {
            return;
        }

        let events = core::mem::take(&mut self.events);
        self.app.update(&events, &mut self.commands);

        for command in self.commands.drain() {
            self.apply(event_loop, command);
            if self.error.is_some() {
                return;
            }
        }
    }
}

impl SurfaceHandles for Window {
    fn pre_present_notify(&self) {
        Window::pre_present_notify(self);
    }

    fn scale_factor(&self) -> f64 {
        Window::scale_factor(self)
    }
}
