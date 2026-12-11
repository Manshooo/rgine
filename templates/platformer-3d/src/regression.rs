use std::{cell::RefCell, error::Error, rc::Rc, time::Duration};

use engine_app::core::glam::Vec3;
use engine_app::platform::{
    Commands, Input, InputEvent, InputTimestamp, KeyCode, PhysicalKey, WindowDesc,
};
use engine_app::{App, InputRecording};

use crate::game::Run;

const FIXED_STEP: Duration = Duration::from_nanos(16_666_667);

pub(crate) struct Route {
    pub recording: InputRecording,
    pub progress: Rc<RefCell<Progress>>,
}

impl Route {
    pub fn new(spawn: Vec3) -> Self {
        let mut simulation = App::new().into_simulation();
        let mut windows = Vec::new();
        Commands::default().create_windows(&[WindowDesc::default()], &mut windows);
        let window = windows[0];
        simulation.start_recording();
        for step in 0..150 {
            let inputs: &[(KeyCode, bool)] = match step {
                12 => &[(KeyCode::KeyD, true)],
                36 => &[(KeyCode::KeyD, false), (KeyCode::Escape, true)],
                37 | 57 => &[(KeyCode::Escape, false)],
                42 => &[(KeyCode::KeyD, true)],
                48 => &[(KeyCode::KeyD, false)],
                56 => &[(KeyCode::Escape, true)],
                58 => &[(KeyCode::KeyA, true)],
                121 => &[(KeyCode::KeyA, false)],
                _ => &[],
            };
            simulation.queue_input(inputs.iter().map(|&(key, pressed)| InputEvent {
                window,
                timestamp: InputTimestamp::Received(Duration::ZERO),
                input: Input::Key {
                    key: PhysicalKey::Code(key),
                    pressed,
                    repeat: false,
                },
            }));
            simulation.advance(FIXED_STEP);
        }
        Self {
            recording: simulation
                .finish_recording()
                .expect("route recording active"),
            progress: Rc::new(RefCell::new(Progress {
                spawn,
                stage: 0,
                paused_at: None,
                failure: None,
            })),
        }
    }
}

const STEPS: [&str; 7] = [
    "boot", "move", "collect", "pause", "resume", "fall", "respawn",
];

pub(crate) struct Progress {
    spawn: Vec3,
    stage: usize,
    paused_at: Option<Vec3>,
    failure: Option<String>,
}

impl Progress {
    pub fn observe(&mut self, position: Vec3, run: &Run, hud: Option<(usize, usize, bool)>) {
        let Some(&step) = STEPS.get(self.stage) else {
            return;
        };
        if self.failure.is_some() {
            return;
        }
        if hud != Some((run.coins, 4, run.paused)) {
            self.failure = Some(format!("wrong HUD at {step}: {hud:?}"));
            return;
        }
        if run.paused && self.paused_at.is_some_and(|previous| previous != position) {
            self.failure = Some(format!("player moved while paused at {position:?}"));
            return;
        }
        let passed = match step {
            "boot" => run.coins == 0 && (position.x - self.spawn.x).abs() < 0.01,
            "move" => position.x > self.spawn.x + 0.2,
            "collect" => run.coins == 1,
            "pause" => {
                if run.paused {
                    self.paused_at = Some(position);
                }
                run.paused && run.coins == 1
            }
            "resume" => !run.paused && run.coins == 1,
            "fall" => run.respawn_pending && position.y < -4.0,
            "respawn" => position.distance(self.spawn) < 0.05 && run.coins == 1,
            _ => unreachable!(),
        };
        if passed {
            println!(
                "platformer route: {step} passed, position={position:?}, coins={}",
                run.coins
            );
            self.stage += 1;
        }
    }

    pub fn finish(&self, frames: usize) -> Result<(), Box<dyn Error>> {
        if let Some(failure) = &self.failure {
            return Err(format!("platformer route: {failure}").into());
        }
        if let Some(step) = STEPS.get(self.stage) {
            return Err(format!("platformer route stopped at {step} after {frames} frames").into());
        }
        println!("platformer route: passed after {frames} presented frames");
        Ok(())
    }
}
