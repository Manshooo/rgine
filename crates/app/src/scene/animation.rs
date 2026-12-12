//! One-shot rigid animation and camera direction on the shared game clock.
use std::{collections::VecDeque, io, sync::Arc, time::Duration};

use engine_asset::gltf_prop::AnimatedProp;
use engine_core::glam::Mat4;
use engine_ecs::Component;
use engine_render::scene::{MeshRegistry, SceneObject};

use crate::{
    GameTime,
    reference::{FrameError, FrameSnapshot, Pose},
};

struct Model {
    asset: AnimatedProp,
    // Registry output is flattened in instance, then primitive order.
    primitives: Vec<(usize, SceneObject)>,
}

/// A shot follows one clip. Attach endpoints to moving frames, even different ones.
#[derive(Clone, Copy, Debug)]
pub struct Shot {
    pub clip: usize,
    pub from: Pose,
    pub to: Pose,
}

/// The eye is expressed in the destination frame at the snapshot's game time.
#[derive(Clone, Copy, Debug)]
pub struct ShotSample {
    pub eye: Pose,
    /// True only for the final sample. Gameplay owns the camera thereafter.
    pub handoff: bool,
}

/// Attach alongside [super::Transform]. Clones share GPU keys and immutable curves,
/// but have independent clocks, shot queues and local matrices.
#[derive(Component, Clone)]
pub struct AnimationPlayer {
    model: Arc<Model>,
    matrices: Vec<Mat4>,
    current: Option<Playback>,
    shots: VecDeque<Shot>,
}

#[derive(Clone, Copy)]
struct Playback {
    clip: usize,
    start: Duration,
    duration: Duration,
}

impl AnimationPlayer {
    /// Register once, initially in the bind pose.
    pub fn new(asset: AnimatedProp, registry: &mut MeshRegistry) -> io::Result<Self> {
        let prop = asset.prop();
        let objects = registry.register_prop(prop)?;
        let primitives = prop
            .instances
            .iter()
            .enumerate()
            .flat_map(|(i, instance)| std::iter::repeat_n(i, prop.meshes[instance.mesh].len()))
            .zip(objects)
            .collect();
        let matrices = prop
            .instances
            .iter()
            .map(|i| Mat4::from_cols_array(&i.transform))
            .collect();
        Ok(Self {
            model: Arc::new(Model { asset, primitives }),
            matrices,
            current: None,
            shots: VecDeque::new(),
        })
    }

    /// Current concatenated pose in mesh instance order.
    pub fn matrices(&self) -> &[Mat4] {
        &self.matrices
    }

    pub(super) fn objects(&self, root: Mat4) -> impl Iterator<Item = SceneObject> + '_ {
        self.model
            .primitives
            .iter()
            .map(move |(slot, object)| SceneObject {
                transform: root * self.matrices[*slot],
                ..*object
            })
    }

    fn start(&mut self, clip: usize, start: Duration) -> Option<()> {
        let duration = self.model.asset.duration(clip)?;
        self.model
            .asset
            .sample(clip, Duration::ZERO, &mut self.matrices)?;
        self.current = Some(Playback {
            clip,
            start,
            duration,
        });
        Some(())
    }

    /// Start or restart a standalone clip, replacing any queued shots.
    /// A missing clip leaves playback unchanged.
    pub fn play(&mut self, clip: usize, now: GameTime) -> Option<()> {
        self.start(clip, now.elapsed)?;
        self.shots.clear();
        Some(())
    }

    /// Update standalone playback. Reports completion once and holds the final pose.
    /// Pass the game clock, which stays constant during explicit pause.
    pub fn update(&mut self, now: GameTime) -> bool {
        if !self.shots.is_empty() {
            return false;
        }
        self.sample(now.elapsed)
    }

    fn sample(&mut self, now: Duration) -> bool {
        let Some(current) = self.current else {
            return false;
        };
        let elapsed = now.saturating_sub(current.start);
        self.model
            .asset
            .sample(current.clip, elapsed, &mut self.matrices)
            .expect("validated clip");
        if elapsed >= current.duration {
            self.current = None;
            return true;
        }
        false
    }

    /// Begin an automatic sequence. Empty sequences and unknown clips are rejected
    /// before replacing the previous playback.
    pub fn play_shots(
        &mut self,
        shots: impl IntoIterator<Item = Shot>,
        now: GameTime,
    ) -> Option<()> {
        let shots: VecDeque<_> = shots.into_iter().collect();
        for shot in &shots {
            self.model.asset.duration(shot.clip)?;
        }
        self.start(shots.front()?.clip, now.elapsed)?;
        self.shots = shots;
        Some(())
    }

    /// Advance both camera and model, including across skipped clip boundaries.
    /// After handoff this returns `Ok(None)` until the next sequence.
    pub fn update_shots(
        &mut self,
        frames: &FrameSnapshot,
    ) -> Result<Option<ShotSample>, FrameError> {
        let now = frames.time().elapsed;
        while let Some(shot) = self.shots.front().copied() {
            let current = self.current.expect("active shot");
            let elapsed = now.saturating_sub(current.start);
            if elapsed >= current.duration && self.shots.len() > 1 {
                self.shots.pop_front();
                self.start(self.shots[0].clip, current.start + current.duration)
                    .expect("validated shot");
                continue;
            }
            let from = frames.convert(shot.from, shot.to.frame)?;
            let to = frames.convert(shot.to, shot.to.frame)?;
            let handoff = self.sample(now);
            let eye = if handoff {
                self.shots.clear();
                to
            } else {
                let t = elapsed.div_duration_f64(current.duration);
                Pose {
                    frame: to.frame,
                    position: from.position.lerp(to.position, t),
                    orientation: from.orientation.slerp(to.orientation, t),
                }
            };
            return Ok(Some(ShotSample { eye, handoff }));
        }
        Ok(None)
    }
}
