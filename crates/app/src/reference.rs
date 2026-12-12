//! Rigid poses at a single game instant (ADR 0042).
//! The application owns the frame names, trajectories and choice of root.

use std::collections::BTreeMap;
use std::fmt;

use engine_core::glam::{DQuat, DVec3};

use crate::GameTime;

/// Stable within an application-defined root. Local name zero denotes the root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FrameId {
    /// Namespace shared by all related frames.
    pub root: u64,
    /// A name independent of the current ECS world or camera.
    pub local: u64,
}

impl FrameId {
    /// The inertial reference chosen by the application.
    pub const fn root(root: u64) -> Self {
        Self { root, local: 0 }
    }
}

/// A rigid attachment. Evaluate moving objects at the snapshot's game time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Frame in which both components are expressed.
    pub frame: FrameId,
    /// Metres, in right-handed coordinates.
    pub position: DVec3,
    /// Active rotation from object axes to frame axes.
    pub orientation: DQuat,
}

/// A snapshot or conversion could not represent the requested pose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FrameError {
    /// The frame belongs to another root.
    Unrelated(FrameId),
    /// No motion was supplied for this frame.
    Unknown(FrameId),
    /// A frame was supplied twice, or would overwrite the root.
    Duplicate(FrameId),
    /// Non-finite coordinates or a non-unit rotation.
    InvalidPose(FrameId),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (reason, frame) = match self {
            Self::Unrelated(id) => ("unrelated root", id),
            Self::Unknown(id) => ("unknown frame", id),
            Self::Duplicate(id) => ("duplicate frame", id),
            Self::InvalidPose(id) => ("invalid rigid pose", id),
        };
        write!(f, "{reason} for frame {}:{}", frame.root, frame.local)
    }
}

impl std::error::Error for FrameError {}

impl Pose {
    fn checked(self) -> Result<Self, FrameError> {
        if !self.position.is_finite() || !self.orientation.is_normalized() {
            return Err(FrameError::InvalidPose(self.frame));
        }
        Ok(Self {
            orientation: self.orientation.normalize(),
            ..self
        })
    }
}

/// Immutable origins and orientations in root space for one game instant.
#[derive(Debug)]
pub struct FrameSnapshot {
    time: GameTime,
    root: u64,
    frames: BTreeMap<FrameId, Pose>,
}

impl FrameSnapshot {
    /// Supply each frame's ID, origin in metres and rotation into root axes.
    /// The identity root is implicit, so an empty collection is valid.
    pub fn new(
        time: GameTime,
        root: u64,
        frames: impl IntoIterator<Item = (FrameId, DVec3, DQuat)>,
    ) -> Result<Self, FrameError> {
        let id = FrameId::root(root);
        let mut poses = BTreeMap::from([(
            id,
            Pose {
                frame: id,
                position: DVec3::ZERO,
                orientation: DQuat::IDENTITY,
            },
        )]);
        for (frame, position, orientation) in frames {
            if frame.root != root {
                return Err(FrameError::Unrelated(frame));
            }
            let pose = Pose {
                frame: id,
                position,
                orientation,
            }
            .checked()
            .map_err(|_| FrameError::InvalidPose(frame))?;
            if poses.insert(frame, pose).is_some() {
                return Err(FrameError::Duplicate(frame));
            }
        }
        Ok(Self {
            time,
            root,
            frames: poses,
        })
    }

    /// Evaluation instant for all moving objects and cameras in this snapshot.
    pub fn time(&self) -> GameTime {
        self.time
    }

    fn in_root(&self, frame: FrameId) -> Result<Pose, FrameError> {
        if frame.root != self.root {
            return Err(FrameError::Unrelated(frame));
        }
        self.frames
            .get(&frame)
            .copied()
            .ok_or(FrameError::Unknown(frame))
    }

    /// Re-express a pose through the shared root without advancing time.
    pub fn convert(&self, pose: Pose, frame: FrameId) -> Result<Pose, FrameError> {
        let from = self.in_root(pose.frame)?;
        let to = self.in_root(frame)?;
        let pose = pose.checked()?;
        // Preserve local detail without adding and subtracting a large origin.
        if pose.frame == frame {
            return Ok(pose);
        }
        let position = from.position + from.orientation * pose.position;
        let orientation = from.orientation * pose.orientation;
        let inverse = to.orientation.conjugate();
        Pose {
            frame,
            position: inverse * (position - to.position),
            orientation: inverse * orientation,
        }
        .checked()
    }
}
