use std::any::TypeId;

use engine_core::glam::{EulerRot, Mat4, Quat, Vec3};
use engine_render::{
    canvas::{Affine2, Canvas, Rect, Vec2},
    scene::SceneCamera,
};
use engine_scene::{ObjectId, TruthObject};
use serde::{Deserialize, Serialize};

use crate::document::optional_field;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(transparent)]
pub(crate) struct Scale(pub [f32; 3]);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
}

impl Pose {
    pub fn from_authored(object: &TruthObject, fallback_index: &mut usize) -> Result<Self, String> {
        let position = optional_field::<[f32; 3]>(object, "position")?.map_or_else(
            || {
                let index = *fallback_index;
                *fallback_index += 1;
                Vec3::new((index % 8) as f32 * 1.5, 0.0, (index / 8) as f32 * 1.5)
            },
            Vec3::from_array,
        );
        let pose = Self {
            position,
            rotation: optional_field::<[f32; 3]>(object, "rotation")?
                .map_or(Vec3::ZERO, Vec3::from_array),
            scale: optional_field::<Scale>(object, "scale")?
                .map_or(Vec3::ONE, |scale| Vec3::from_array(scale.0)),
        };
        if !pose.matrix().is_finite() || pose.scale.min_element() <= 0.0 {
            return Err("expected a finite transform with positive scale".to_owned());
        }
        Ok(pose)
    }

    pub fn matrix(self) -> Mat4 {
        let rotation = self.rotation.map(f32::to_radians);
        Mat4::from_scale_rotation_translation(
            self.scale,
            Quat::from_euler(EulerRot::XYZ, rotation.x, rotation.y, rotation.z),
            self.position,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Translate,
    Rotate,
    Scale,
}

impl Mode {
    pub fn field(self) -> &'static str {
        match self {
            Self::Translate => "position",
            Self::Rotate => "rotation",
            Self::Scale => "scale",
        }
    }

    pub fn field_type(self) -> TypeId {
        match self {
            Self::Translate | Self::Rotate => TypeId::of::<[f32; 3]>(),
            Self::Scale => TypeId::of::<Scale>(),
        }
    }

    fn values(self, pose: &mut Pose) -> &mut Vec3 {
        match self {
            Self::Translate => &mut pose.position,
            Self::Rotate => &mut pose.rotation,
            Self::Scale => &mut pose.scale,
        }
    }
}

const AXES: [(Vec3, [f32; 4]); 3] = [
    (Vec3::X, [1.0, 0.25, 0.21, 1.0]),
    (Vec3::Y, [0.28, 1.0, 0.37, 1.0]),
    (Vec3::Z, [0.27, 0.59, 1.0, 1.0]),
];

#[derive(Clone, Copy)]
struct Handle {
    direction: Vec2,
    pixels_per_unit: f32,
}

pub(crate) struct Handles {
    center: Vec2,
    axes: [Option<Handle>; 3],
}

impl Handles {
    #[cfg(test)]
    pub fn test_drag_points(&self) -> (Vec2, Vec2) {
        let direction = self.axes[0].unwrap().direction;
        (
            self.center + direction * 44.0,
            self.center + direction * 64.0,
        )
    }

    pub fn project(
        camera: SceneCamera,
        region: [u32; 4],
        scale: f32,
        pose: Pose,
        mode: Mode,
    ) -> Option<Self> {
        let [x, y, width, height] = region;
        let clip = camera.clip_from_world([width, height])?;
        let project = |point: Vec3| {
            let p = clip * point.extend(1.0);
            let ndc = p.truncate() / p.w;
            (p.w > 0.0 && ndc.is_finite()).then(|| {
                (Vec2::new(x as f32, y as f32)
                    + Vec2::new((ndc.x + 1.0) * width as f32, (1.0 - ndc.y) * height as f32) * 0.5)
                    / scale
            })
        };
        let center = project(pose.position)?;
        let depth = (camera.view * pose.position.extend(1.0)).z.abs();
        let step = (depth * 0.01).max(0.001);
        // Translate in world space. Rotation and scale operate about the object's axes.
        let rotation = Pose {
            position: Vec3::ZERO,
            scale: Vec3::ONE,
            ..pose
        }
        .matrix();
        let axes = AXES.map(|(axis, _)| {
            let axis = if mode == Mode::Translate {
                axis
            } else {
                rotation.transform_vector3(axis)
            };
            let delta = project(pose.position + axis * step)? - center;
            let pixels_per_unit = delta.length() / step;
            (pixels_per_unit.is_finite() && pixels_per_unit > 0.0).then_some(Handle {
                direction: delta.try_normalize()?,
                pixels_per_unit,
            })
        });
        Some(Self { center, axes })
    }

    pub fn draw(&self, canvas: &mut Canvas, bounds: Rect) {
        canvas.push_clip(bounds);
        for (handle, (_, color)) in self.axes.into_iter().zip(AXES) {
            let Some(handle) = handle else { continue };
            let end = self.center + handle.direction * 45.0;
            canvas.line(self.center, end, 2.5, Affine2::IDENTITY, color);
            canvas.solid_quad(
                Rect::from_min_size(end - Vec2::splat(4.0), Vec2::splat(8.0)),
                Affine2::IDENTITY,
                color,
            );
        }
        canvas.pop_clip();
    }

    fn hit(&self, pixel: Vec2) -> Option<(usize, Handle)> {
        let delta = pixel - self.center;
        self.axes
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(index, handle)| {
                let handle = handle?;
                let distance = (delta
                    - handle.direction * delta.dot(handle.direction).clamp(12.0, 45.0))
                .length();
                (distance < 7.0).then_some((index, handle, distance))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(index, handle, _)| (index, handle))
    }
}

struct Drag {
    id: ObjectId,
    mode: Mode,
    axis: usize,
    handle: Handle,
    start: Vec2,
    original: Pose,
    current: Pose,
}

#[derive(Default)]
pub(crate) struct Gizmo {
    pub mode: Option<Mode>,
    drag: Option<Drag>,
}

impl Gizmo {
    pub fn start(
        &mut self,
        id: ObjectId,
        mode: Mode,
        pose: Pose,
        handles: &Handles,
        pixel: Vec2,
    ) -> bool {
        let Some((axis, handle)) = handles.hit(pixel) else {
            return false;
        };
        self.drag = Some(Drag {
            id,
            mode,
            axis,
            handle,
            start: pixel,
            original: pose,
            current: pose,
        });
        true
    }

    pub fn move_to(&mut self, pixel: Vec2) -> bool {
        let Some(drag) = &mut self.drag else {
            return false;
        };
        let travel = (pixel - drag.start).dot(drag.handle.direction);
        let value = drag.mode.values(&mut drag.original)[drag.axis];
        let next = match drag.mode {
            Mode::Translate => value + travel / drag.handle.pixels_per_unit,
            Mode::Rotate => value + travel,
            Mode::Scale => value * (travel / 90.0).exp(),
        };
        if next.is_finite() && (drag.mode != Mode::Scale || next > 0.0) {
            drag.mode.values(&mut drag.current)[drag.axis] = next;
        }
        true
    }

    pub fn cancel(&mut self) -> bool {
        self.drag.take().is_some()
    }

    pub fn preview(&self) -> Option<(ObjectId, Pose)> {
        self.drag.as_ref().map(|drag| (drag.id, drag.current))
    }

    pub fn finish(&mut self) -> Option<(ObjectId, Mode, [f32; 3])> {
        let mut drag = self.drag.take()?;
        (drag.current != drag.original).then(|| {
            (
                drag.id,
                drag.mode,
                drag.mode.values(&mut drag.current).to_array(),
            )
        })
    }
}
