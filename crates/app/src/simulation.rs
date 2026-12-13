//! Fixed-step simulation shared by the platform runner and headless callers.

use std::any::Any;
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use engine_core::time::Clock;
use engine_ecs::{Resources, Schedule, World};
use engine_platform::{Input, InputEvent};

use crate::capture::{Pending, Spans};
use crate::{InputActions, InputRecording, ReplayError};

/// Timing and catch-up policy for the fixed simulation.
#[derive(Debug, Clone, Copy)]
pub struct FixedStep {
    duration: Duration,
    max_steps: NonZeroU32,
}

impl FixedStep {
    /// Sets the simulation step and the maximum number run per frame.
    ///
    /// # Panics
    ///
    /// If the duration is zero.
    #[must_use]
    pub fn new(duration: Duration, max_steps: NonZeroU32) -> Self {
        assert!(!duration.is_zero(), "fixed timestep must be positive");
        Self {
            duration,
            max_steps,
        }
    }
}

impl Default for FixedStep {
    fn default() -> Self {
        Self::new(
            Duration::from_nanos(16_666_667),
            NonZeroU32::new(8).unwrap(),
        )
    }
}

/// End of the current game interval, measured from tick zero.
/// Both counters advance only on unpaused fixed steps.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GameTime {
    /// Number of simulation ticks since the start of the game.
    pub tick: u64,
    /// Exact sum of their fixed durations.
    pub elapsed: Duration,
}

/// Set this resource during input routing to pause or resume on this step.
/// Changes from scheduled systems take effect on the next step.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GamePaused(pub bool);

/// Fixed-step timing and resources available to each app system.
#[derive(Default)]
pub struct StepContext {
    resources: Resources,
    delta: Duration,
    index: u64,
    game_time: GameTime,
    paused: bool,
    input: Vec<InputEvent>,
    actions: Option<Box<dyn Any + Send + Sync>>,
    pub(crate) profile: Option<Spans>,
}

impl StepContext {
    /// The same fixed duration on every step of a simulation.
    #[must_use]
    pub fn delta(&self) -> Duration {
        self.delta
    }

    /// The current input/replay step number, starting at one, including pauses.
    #[must_use]
    pub fn index(&self) -> u64 {
        self.index
    }

    /// Shared by all systems, including updates that aggregate several ticks.
    #[must_use]
    pub fn game_time(&self) -> GameTime {
        self.game_time
    }

    /// Whether game time is frozen for this entire step.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// The ordered input batch assigned to this step.
    #[must_use]
    pub fn input(&self) -> &[InputEvent] {
        &self.input
    }

    /// The resolved actions for the type installed with [`crate::App::set_input_actions`].
    pub fn actions<A: 'static>(&self) -> Option<&InputActions<A>> {
        self.actions.as_ref()?.downcast_ref()
    }

    /// Allows systems to push or pop contexts for the next step's input.
    pub fn actions_mut<A: 'static>(&mut self) -> Option<&mut InputActions<A>> {
        self.actions.as_mut()?.downcast_mut()
    }

    /// The resources registered with the app.
    #[must_use]
    pub fn resources(&self) -> &Resources {
        &self.resources
    }

    /// Mutably borrows the app's resources.
    pub fn resources_mut(&mut self) -> &mut Resources {
        &mut self.resources
    }
}

type RouteInput = Box<dyn FnMut(&mut StepContext)>;

/// The world and schedule for a fixed-step application. It can run without
/// a window or wall-clock timing.
#[derive(Default)]
pub struct Simulation {
    pub(crate) world: World,
    pub(crate) schedule: Schedule<StepContext>,
    pub(crate) context: StepContext,
    pub(crate) fixed_step: FixedStep,
    pub(crate) clock: Clock,
    pending_input: Vec<InputEvent>,
    recording: Option<InputRecording>,
    route_input: Option<RouteInput>,
}

impl Simulation {
    pub(crate) fn tick_duration(&self) -> Duration {
        self.fixed_step.duration
    }

    pub(crate) fn restore_time(&mut self, time: GameTime, paused: bool) -> std::io::Result<()> {
        if self.recording.is_some() || !self.pending_input.is_empty() {
            return Err(std::io::Error::other(
                "cannot restore during recording or with pending input",
            ));
        }
        self.context.game_time = time;
        self.context.paused = paused;
        self.set_paused(paused);
        self.clock = Clock::new();
        Ok(())
    }

    /// Last completed game tick, initially zero.
    #[must_use]
    pub fn game_time(&self) -> GameTime {
        self.context.game_time()
    }

    /// Set the pause state before the next step. Input processing continues.
    pub fn set_paused(&mut self, paused: bool) {
        self.context.resources.insert(GamePaused(paused));
    }

    pub(crate) fn set_input_actions<A: Copy + Eq + Send + Sync + 'static>(
        &mut self,
        actions: InputActions<A>,
        mut intercept: impl FnMut(&InputEvent, &mut InputActions<A>, &mut Resources) -> bool + 'static,
    ) {
        self.context.actions = Some(Box::new(actions));
        self.route_input = Some(Box::new(move |context| {
            let actions = context
                .actions
                .as_mut()
                .and_then(|actions| actions.downcast_mut::<InputActions<A>>())
                .expect("resolver installed with its routing callback");
            actions.begin_step();
            for event in &context.input {
                let consumed = intercept(event, actions, &mut context.resources);
                actions.route(event, consumed);
            }
        }));
    }

    /// Advances by the elapsed frame duration and returns the number of steps
    /// actually run. Whole steps beyond the catch-up limit are discarded.
    pub fn advance(&mut self, elapsed: Duration) -> u32 {
        self.advance_profiled(elapsed, None)
    }

    pub(crate) fn advance_profiled(
        &mut self,
        elapsed: Duration,
        mut profile: Option<&mut Pending>,
    ) -> u32 {
        let steps = self.clock.accumulate(
            elapsed,
            self.fixed_step.duration,
            self.fixed_step.max_steps.get(),
        );
        if let Some(profile) = &mut profile {
            profile.catch_up_steps += steps.saturating_sub(1);
        }
        for _ in 0..steps {
            // Assign all queued input to the first available step. Further
            // catch-up steps receive empty batches until new input arrives.
            std::mem::swap(&mut self.context.input, &mut self.pending_input);
            if let Some(recording) = &mut self.recording {
                recording.steps.push(self.context.input.clone());
            }
            self.run_step(profile.as_deref_mut());
            self.context.input.clear();
        }
        steps
    }

    /// The fraction of the next fixed step accumulated by [`Self::advance`].
    /// Use it to interpolate presentation between the last two completed poses.
    #[must_use]
    pub fn interpolation_alpha(&self) -> f32 {
        self.clock
            .remainder()
            .div_duration_f64(self.fixed_step.duration) as f32
    }

    fn run_step(&mut self, mut profile: Option<&mut Pending>) {
        let start = profile.as_ref().map(|_| Instant::now());
        if let Some(profile) = &mut profile {
            self.context.profile = Some(std::mem::take(&mut profile.spans));
            profile.fixed_steps += 1;
            profile.input_events += self.context.input.len();
        }
        self.context.delta = self.fixed_step.duration;
        self.context.index += 1;
        if let Some(route_input) = &mut self.route_input {
            let start = self.context.profile.as_ref().map(|_| Instant::now());
            route_input(&mut self.context);
            if let Some((profile, start)) = self.context.profile.as_mut().zip(start) {
                profile.push("route input actions", start);
            }
        }
        // Sample once after routing so every stage sees the same interval,
        // including during replay and multiple steps in one render frame.
        self.context.paused = self
            .context
            .resources
            .get::<GamePaused>()
            .is_some_and(|p| p.0);
        if !self.context.paused {
            self.context.game_time.tick += 1;
            self.context.game_time.elapsed += self.context.delta;
        }
        self.schedule.run(&mut self.world, &mut self.context);
        crate::scene::publish_transforms(&mut self.world);
        if let Some((profile, start)) = profile.zip(start) {
            profile.spans = self.context.profile.take().expect("step capture installed");
            profile.spans.push("fixed step", start);
        }
    }

    /// The world after the latest completed simulation step.
    #[must_use]
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Mutably borrows the world between advances. Call
    /// [`crate::scene::publish_transforms`] after a batch of local pose edits.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// The app's current resources.
    #[must_use]
    pub fn resources(&self) -> &Resources {
        self.context.resources()
    }

    /// Buffers input in arrival order for the next fixed step.
    pub fn queue_input(&mut self, events: impl IntoIterator<Item = InputEvent>) {
        self.pending_input.extend(events);
    }

    pub(crate) fn discard_suspended_input(&mut self) {
        // The old window's cancellation must reach the first step after resume.
        self.pending_input
            .retain(|event| event.input == Input::Cancelled);
    }

    /// Starts recording the next step and returns whether a new recording began.
    pub fn start_recording(&mut self) -> bool {
        if self.recording.is_some() {
            return false;
        }
        self.recording = Some(InputRecording::new(
            self.fixed_step.duration,
            self.context.index,
        ));
        true
    }

    /// Stops recording and returns the recorded fixed steps, if active.
    pub fn finish_recording(&mut self) -> Option<InputRecording> {
        self.recording.take()
    }

    /// Plays each recorded batch through the normal fixed-step schedule.
    /// Start from the original world, systems, and resources. The wall-clock
    /// accumulator is left untouched.
    pub fn replay(&mut self, recording: &InputRecording) -> Result<(), ReplayError> {
        self.validate_replay(recording)?;
        for input in &recording.steps {
            self.replay_step(input, None);
        }
        Ok(())
    }

    pub(crate) fn validate_replay(&self, recording: &InputRecording) -> Result<(), ReplayError> {
        recording.validate(self.fixed_step.duration, self.context.index)?;
        if self.recording.is_some() || !self.pending_input.is_empty() {
            return Err(ReplayError::LiveInputActive);
        }
        Ok(())
    }

    pub(crate) fn replay_step(&mut self, input: &[InputEvent], profile: Option<&mut Pending>) {
        self.context.input.extend_from_slice(input);
        self.run_step(profile);
        self.context.input.clear();
    }
}
