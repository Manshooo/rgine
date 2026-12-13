//! ECS components read by the scene renderer after the fixed schedule completes.

mod animation;
mod follow;
mod hierarchy;
#[cfg(feature = "primitives")]
mod primitive;
#[cfg(feature = "primitives")]
pub use primitive::{install_primitive, primitive_components};
#[cfg(test)]
mod hierarchy_tests;
#[cfg(test)]
mod two_body;

use std::time::Duration;

pub use animation::{AnimationPlayer, Shot, ShotSample};
pub use follow::FollowCamera;
pub(crate) use follow::FollowState;
pub(crate) use hierarchy::refresh_transforms;
pub use hierarchy::{
    LocalTransform, PresentationPose, ReparentError, ReparentPolicy, ResetInterpolation,
    WorldTransform, publish_transforms, reparent,
};

use crate::reference::{FrameError, FrameSnapshot, Pose};
use engine_core::glam::{Mat4, Quat, Vec3};
use engine_ecs::{Component, Entity, World};
use engine_render::scene::{Scene, SceneCamera, SceneObject};

pub use engine_render::scene::{
    DirectionalLight, HemisphereLight, Mesh, MeshKey, MeshRegistry, PbrMaterial,
    SpecularEnvironment,
};

/// A world-space transform for a camera or a renderable object.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    /// Position in world units.
    pub translation: Vec3,
    /// Orientation in world space. Cameras look along local negative Z.
    pub rotation: Quat,
    /// Local scale for mesh instances.
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl Transform {
    fn matrix(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

/// Extract disposable ECS transforms from poses evaluated at one game tick.
/// Install [`Self::eye`] on the camera and [`Self::object`] on its visible meshes.
pub struct RelativeCamera<'a> {
    snapshot: &'a FrameSnapshot,
    eye: Pose,
}

impl<'a> RelativeCamera<'a> {
    /// Select the eye's frame as the common render frame.
    pub fn new(snapshot: &'a FrameSnapshot, eye: Pose) -> Result<Self, FrameError> {
        Ok(Self {
            snapshot,
            eye: snapshot.convert(eye, eye.frame)?,
        })
    }

    /// The view matrix applies only the inverse eye rotation.
    pub fn eye(&self) -> Transform {
        Transform {
            rotation: self.eye.orientation.as_quat().normalize(),
            ..Transform::default()
        }
    }

    /// Subtract the eye in double precision before narrowing to render units.
    pub fn object(&self, pose: Pose, scale: Vec3) -> Result<Transform, FrameError> {
        let object = self.snapshot.convert(pose, self.eye.frame)?;
        let translation = (object.position - self.eye.position).as_vec3();
        if !translation.is_finite() {
            return Err(FrameError::InvalidPose(pose.frame));
        }
        Ok(Transform {
            translation,
            rotation: object.orientation.as_quat().normalize(),
            scale,
        })
    }
}

/// Perspective settings for an entity with a transform.
///
/// The scene uses the first camera in ECS query order.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Vertical field of view in radians.
    pub vertical_fov: f32,
    /// Positive distance to the near clipping plane.
    pub near: f32,
    /// Distance to the far clipping plane.
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            vertical_fov: std::f32::consts::FRAC_PI_3,
            near: 0.1,
            far: 100.0,
        }
    }
}

/// An opaque mesh instance on an entity with a transform.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Renderable {
    /// Stable key from the app's mesh registry.
    pub mesh: MeshKey,
    /// Linear RGBA color of the primitive.
    pub color: [f32; 4],
}

/// Static node matrix relative to the entity transform. Preserves nested scale and shear.
#[derive(Component, Clone, Copy, Debug)]
pub struct NodeMatrix(pub Mat4);

/// Sample the same pose used for drawing, without modifying fixed-step state.
/// Alpha zero selects the previous sample, one selects the latest.
pub fn presentation_pose(world: &World, entity: Entity, alpha: f32) -> Option<PresentationPose> {
    sample(world, entity, alpha).map(|(pose, _)| pose)
}

fn sample(world: &World, entity: Entity, alpha: f32) -> Option<(PresentationPose, bool)> {
    if let Some(published) = world.get::<WorldTransform>(entity) {
        return Some(published.sample(world, alpha));
    }
    let transform = *world.get::<Transform>(entity)?;
    #[cfg(feature = "physics")]
    if let Some(samples) = world.get::<crate::physics::PhysicsInterpolation>(entity)
        && let Some(pose) = samples.sample(alpha)
    {
        return Some((
            PresentationPose {
                matrix: Mat4::from_scale_rotation_translation(
                    transform.scale,
                    pose.rotation,
                    pose.translation,
                ),
                orientation: pose.rotation,
            },
            samples.is_moving(),
        ));
    }
    Some((
        PresentationPose {
            matrix: transform.matrix(),
            orientation: transform.rotation,
        },
        false,
    ))
}

#[cfg(test)]
pub(crate) fn extract(world: &World) -> Scene {
    let mut scene = Scene::default();
    extract_into(
        world,
        &mut scene,
        1.0,
        &mut FollowState::default(),
        Duration::ZERO,
    );
    scene
}

pub(crate) fn extract_into(
    world: &World,
    scene: &mut Scene,
    alpha: f32,
    follow: &mut FollowState,
    elapsed: Duration,
) -> bool {
    let mut interpolating = false;
    let mut transform_at = |entity| {
        let (pose, moving) = sample(world, entity, alpha)?;
        interpolating |= moving;
        Some(pose)
    };
    scene.camera = None;
    scene.objects.clear();
    let mut following = false;
    let mut settling = false;
    world.query::<&Camera>().for_each(|entity, camera| {
        if scene.camera.is_some() {
            return;
        }
        let Some(pose) = transform_at(entity) else {
            return;
        };
        let view = world.get::<FollowCamera>(entity).and_then(|config| {
            let target = transform_at(config.target)?;
            let (view, moving) =
                follow.view(entity, &config, target.matrix.w_axis.truncate(), elapsed)?;
            following = true;
            Some((view, moving))
        });
        let (view, damping) = view.unwrap_or_else(|| {
            (
                Mat4::from_rotation_translation(pose.orientation, pose.matrix.w_axis.truncate())
                    .inverse(),
                false,
            )
        });
        scene.camera = Some(SceneCamera {
            view,
            vertical_fov: camera.vertical_fov,
            near: camera.near,
            far: camera.far,
        });
        settling = damping;
    });
    if !following {
        *follow = FollowState::default();
    }
    world.query::<&Renderable>().for_each(|entity, renderable| {
        if let Some(pose) = transform_at(entity) {
            scene.objects.push(SceneObject {
                mesh: renderable.mesh,
                transform: pose.matrix
                    * world
                        .get::<NodeMatrix>(entity)
                        .map_or(Mat4::IDENTITY, |m| m.0),
                color: renderable.color,
            });
        }
    });
    world
        .query::<&AnimationPlayer>()
        .for_each(|entity, player| {
            if let Some(pose) = transform_at(entity) {
                scene.objects.extend(player.objects(pose.matrix));
            }
        });
    #[cfg(feature = "hot-reload")]
    world
        .query::<&crate::hot_reload::PropInstances>()
        .for_each(|entity, instances| {
            if let Some(pose) = transform_at(entity) {
                scene
                    .objects
                    .extend(instances.0.iter().map(|object| SceneObject {
                        transform: pose.matrix * object.transform,
                        ..*object
                    }));
            }
        });
    interpolating || settling
}
