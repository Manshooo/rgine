use std::time::Duration;

use engine_core::glam::{DVec3, Mat4, Vec3};
use engine_ecs::{Component, Entity};

/// Attach to a camera with its own fallback pose. Offsets use world axes.
/// Missing targets restore the fallback and clear damping history.
#[derive(Component, Clone, Copy, Debug)]
pub struct FollowCamera {
    /// Entity whose presentation origin supplies the framing point.
    pub target: Entity,
    /// Offset from the target origin to the desired framing point.
    pub framing_offset: Vec3,
    /// Nonzero vector from the framing point to the eye.
    pub eye_offset: Vec3,
    /// Exponential decay rate in inverse seconds. Zero disables smoothing.
    pub damping: f32,
    reset: u64,
}

impl FollowCamera {
    /// Start centered on the target.
    pub fn new(target: Entity, eye_offset: Vec3, damping: f32) -> Self {
        Self {
            target,
            framing_offset: Vec3::ZERO,
            eye_offset,
            damping,
            reset: 0,
        }
    }

    /// Snap on the next extraction, regardless of teleport distance.
    pub fn reset(&mut self) {
        self.reset = self.reset.wrapping_add(1);
    }
}

/// Owned by the display, never written back into simulation components.
#[derive(Default)]
pub(crate) struct FollowState {
    tracking: Option<(Entity, Entity, u64)>,
    // Retain sub-pixel steps even when the rendered f32 eye cannot move yet.
    center: DVec3,
}

impl FollowState {
    pub(super) fn view(
        &mut self,
        camera: Entity,
        config: &FollowCamera,
        origin: Vec3,
        dt: Duration,
    ) -> Option<(Mat4, bool)> {
        let direction = -config.eye_offset.try_normalize()?;
        let desired = (origin + config.framing_offset).as_dvec3();
        let tracking = Some((camera, config.target, config.reset));
        if self.tracking == tracking && config.damping > 0.0 {
            let weight = -(-f64::from(config.damping) * dt.as_secs_f64()).exp_m1();
            self.center = self.center.lerp(desired, weight);
        } else {
            self.center = desired;
        }
        self.tracking = tracking;
        if self.center.abs_diff_eq(desired, 1e-5) || self.center.as_vec3() == desired.as_vec3() {
            self.center = desired;
        }
        let up = if direction.y.abs() > 0.999 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let view = Mat4::look_to_rh(self.center.as_vec3() + config.eye_offset, direction, up);
        Some((view, self.center != desired))
    }
}
