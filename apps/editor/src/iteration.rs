use std::time::{Duration, Instant};

use engine_scene::ObjectId;

use crate::{
    hierarchy::{Action, Hierarchy},
    preview::Preview,
};

pub(crate) struct Iteration {
    node: ObjectId,
    step: Step,
}

enum Step {
    Warmup(usize),
    Inspect,
    PresentEdit(Instant),
    Play(Instant),
}

impl Iteration {
    pub fn new(hierarchy: &mut Hierarchy<'_>) -> Result<Self, String> {
        if hierarchy.document.project.play.is_none() {
            return Err("iteration Play fixture has no launch command".into());
        }
        hierarchy.act(Action::Add)?;
        Ok(Self {
            node: hierarchy.document.selected.expect("added fixture node"),
            step: Step::Warmup(3),
        })
    }

    pub fn before_draw(&mut self, hierarchy: &mut Hierarchy<'_>) -> Result<(), String> {
        if matches!(self.step, Step::Inspect) {
            hierarchy.act(Action::EditField(self.node, "position"))?;
            if !hierarchy.text("(2.0, 0.0, 0.0)") {
                return Err("could not enter the inspector position".into());
            }
            let start = Instant::now();
            hierarchy.act(Action::Confirm)?;
            self.step = Step::PresentEdit(start);
        }
        Ok(())
    }

    pub fn presented(
        &mut self,
        hierarchy: &mut Hierarchy<'_>,
        preview: &Preview,
    ) -> Result<bool, String> {
        match self.step {
            Step::Warmup(frames) => {
                self.step = if frames == 1 {
                    Step::Inspect
                } else {
                    Step::Warmup(frames - 1)
                };
                Ok(true)
            }
            Step::PresentEdit(start) => {
                if !preview
                    .pose(self.node)
                    .is_some_and(|pose| pose.position.x == 2.0)
                {
                    return Err("presented viewport is missing the inspector position".into());
                }
                measure(
                    "inspector-edit-to-present",
                    start.elapsed(),
                    Duration::from_millis(16),
                )?;
                let start = Instant::now();
                hierarchy.act(Action::Play)?;
                self.step = Step::Play(start);
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    pub fn poll(&self, hierarchy: &Hierarchy<'_>) -> Result<bool, String> {
        let Step::Play(start) = self.step else {
            return Ok(false);
        };
        if hierarchy
            .log
            .iter()
            .any(|line| line.starts_with("Play · ") && line.contains("presented frame"))
        {
            measure(
                "editor-play-to-present",
                start.elapsed(),
                Duration::from_secs(2),
            )?;
            return Ok(true);
        }
        if hierarchy.play.is_none() && !hierarchy.play_after_build
            || start.elapsed() >= Duration::from_secs(5)
        {
            return Err(format!(
                "Play did not present within its 2 s budget after {:.1} ms: {:?}",
                start.elapsed().as_secs_f64() * 1000.0,
                hierarchy.log
            ));
        }
        Ok(false)
    }
}

fn measure(name: &str, elapsed: Duration, budget: Duration) -> Result<(), String> {
    let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
    println!(
        "{name}: {elapsed_ms:.3} ms (budget < {} ms)",
        budget.as_millis()
    );
    if elapsed >= budget {
        return Err(format!(
            "{name} took {elapsed_ms:.3} ms, budget is under {} ms",
            budget.as_millis()
        ));
    }
    Ok(())
}
