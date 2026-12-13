//! Fixed-step spatial publication. Only consecutive local poses inherit a transform.

use engine_core::glam::{Mat4, Quat, Vec3};
use engine_ecs::{ChildOf, Component, Entity, RelationError, Without, World};

/// Parent-relative TRS. An immediate parent without a local pose breaks inheritance.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct LocalTransform {
    /// Translation in the parent's coordinates.
    pub translation: Vec3,
    /// Unit quaternion in the parent's coordinates.
    pub rotation: Quat,
    /// Signed scale along local axes.
    pub scale: Vec3,
}

impl Default for LocalTransform {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl LocalTransform {
    fn pose(self) -> PresentationPose {
        PresentationPose {
            matrix: Mat4::from_scale_rotation_translation(
                self.scale,
                self.rotation,
                self.translation,
            ),
            orientation: self.rotation,
        }
    }

    fn interpolate(self, next: Self, alpha: f32) -> Self {
        if alpha <= 0.0 || self == next {
            return self;
        }
        Self {
            translation: self.translation.lerp(next.translation, alpha),
            rotation: self.rotation.slerp(next.rotation, alpha).normalize(),
            scale: self.scale.lerp(next.scale, alpha),
        }
    }
}

/// An affine mesh pose and a rigid orientation, independent of scale and shear.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct PresentationPose {
    /// World matrix including inherited scale.
    pub matrix: Mat4,
    /// World camera rotation.
    pub orientation: Quat,
}

impl PresentationPose {
    fn compose(self, child: Self) -> Self {
        Self {
            matrix: self.matrix * child.matrix,
            orientation: (self.orientation * child.orientation).normalize(),
        }
    }
}

/// Last fixed-step publication. Read this component from systems, edit the local input.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[component(storage = "sparse")]
pub struct WorldTransform {
    /// Complete affine matrix, including shear.
    pub matrix: Mat4,
    /// Product of local rotations, even under a zero or negative scale.
    pub orientation: Quat,
    parent: Option<Entity>,
    previous: LocalTransform,
    current: LocalTransform,
    moving: bool,
}

impl WorldTransform {
    fn pose(&self) -> PresentationPose {
        PresentationPose {
            matrix: self.matrix,
            orientation: self.orientation,
        }
    }

    pub(super) fn sample(&self, world: &World, alpha: f32) -> (PresentationPose, bool) {
        if !self.moving || alpha >= 1.0 {
            return (self.pose(), self.moving);
        }
        // Walk published links only. Accumulate from the leaf to avoid recursion
        // and stop at the first stationary ancestor (including a snapped branch).
        let mut pose = self.previous.interpolate(self.current, alpha).pose();
        let mut parent = self.parent;
        while let Some(entity) = parent {
            let Some(node) = world.get::<Self>(entity) else {
                return (self.pose(), false);
            };
            if !node.moving {
                pose = node.pose().compose(pose);
                break;
            }
            pose = node
                .previous
                .interpolate(node.current, alpha)
                .pose()
                .compose(pose);
            parent = node.parent;
        }
        (pose, true)
    }
}

/// One-shot marker. Snap this branch on the next publication, e.g. after a teleport.
#[derive(Component, Debug)]
#[component(storage = "sparse")]
pub struct ResetInterpolation;

/// Publish one complete batch of local edits. Returns the number of spatial nodes visited.
pub fn publish_transforms(world: &mut World) -> usize {
    propagate(world, false)
}

pub(crate) fn refresh_transforms(world: &mut World) {
    propagate(world, true);
}

fn propagate(world: &mut World, refresh: bool) -> usize {
    let mut removed = Vec::new();
    world
        .query_filtered::<&WorldTransform, Without<LocalTransform>>()
        .for_each(|id, _| removed.push(id));
    for id in removed {
        world.remove::<WorldTransform>(id);
    }

    let mut inserted = Vec::new();
    let mut resets = Vec::new();
    let mut visited = 0;
    {
        let locals = world.query::<&LocalTransform>();
        let mut published = world.query::<&mut WorldTransform>();
        let teleport = world.query::<&ResetInterpolation>();
        let mut stack = Vec::new();
        world.query::<&LocalTransform>().for_each(|root, _| {
            if world
                .relation_targets::<ChildOf>(root)
                .any(|id| locals.get(id).is_some())
            {
                return;
            }
            stack.push((root, None, PresentationPose::default(), false, false));
            while let Some((id, parent, base, parent_moving, parent_reset)) = stack.pop() {
                let Some(&current) = locals.get(id) else {
                    continue;
                };
                visited += 1;
                let old = published.get(id);
                let marked = teleport.get(id).is_some();
                if marked {
                    resets.push(id);
                }
                let reset = parent_reset
                    || marked
                    || old.is_none_or(|p| p.parent != parent || (refresh && p.current != current));
                let previous = match old {
                    Some(p) if !reset && refresh => p.previous,
                    Some(p) if !reset => p.current,
                    _ => current,
                };
                let pose = base.compose(current.pose());
                // A refresh is not another simulation tick. Preserve the exact
                // sample pair even for a child just snapped under a moving parent.
                let moving = if refresh {
                    !reset && old.is_some_and(|p| p.moving)
                } else {
                    !reset && (parent_moving || previous != current)
                };
                let next = WorldTransform {
                    matrix: pose.matrix,
                    orientation: pose.orientation,
                    parent,
                    previous,
                    current,
                    moving,
                };
                match old {
                    None => inserted.push((id, next)),
                    Some(p) if *p != next => *published.get_mut(id).unwrap() = next,
                    _ => {}
                }
                stack.extend(
                    world
                        .relation_sources::<ChildOf>(id)
                        .map(|child| (child, Some(id), pose, moving, reset)),
                );
            }
        });
    }
    for (id, pose) in inserted {
        world.insert(id, pose).expect("visited live entity");
    }
    for id in resets {
        world.remove::<ResetInterpolation>(id);
    }
    visited
}

/// Which coordinates to preserve when changing a spatial parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReparentPolicy {
    /// Retain local TRS, like a direct ChildOf edit.
    KeepLocal,
    /// Preserve both the world matrix and the rigid orientation.
    KeepWorld,
}

/// A failed spatial edit leaves the local pose and edge intact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReparentError {
    /// A stale handle or a cycle.
    Relation(RelationError),
    /// The child has no spatial input.
    MissingLocal,
    /// The new parent's world matrix cannot be inverted.
    SingularParent,
    /// The required local matrix is incompatible with TRS and the required rotation.
    Unrepresentable,
}

impl std::fmt::Display for ReparentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Relation(e) => e.fmt(f),
            Self::MissingLocal => f.write_str("child has no LocalTransform"),
            Self::SingularParent => f.write_str("parent is singular"),
            Self::Unrepresentable => f.write_str("world pose cannot be preserved with local TRS"),
        }
    }
}

impl std::error::Error for ReparentError {}

fn live_chain(world: &World, mut id: Entity) -> Vec<LocalTransform> {
    let mut chain = Vec::new();
    while let Some(local) = world.get::<LocalTransform>(id) {
        chain.push(*local);
        let Some(parent) = world.relation_targets::<ChildOf>(id).next() else {
            break;
        };
        id = parent;
    }
    chain
}

fn compose_chain(chain: Vec<LocalTransform>) -> PresentationPose {
    chain
        .into_iter()
        .rev()
        .fold(PresentationPose::default(), |base, local| {
            base.compose(local.pose())
        })
}

fn matches_matrix(actual: Mat4, expected: Mat4) -> bool {
    actual
        .to_cols_array()
        .into_iter()
        .zip(expected.to_cols_array())
        .all(|(a, b)| a.is_finite() && b.is_finite() && (a - b).abs() <= 1e-5 * b.abs().max(1.0))
}

fn relative_pose(
    world: &World,
    child: Entity,
    parent: Option<Entity>,
) -> Result<LocalTransform, ReparentError> {
    let chain = parent.map(|id| live_chain(world, id)).unwrap_or_default();
    // A rotated product can round a zero determinant away from zero.
    // Only the new parent chain needs to be invertible.
    if chain
        .iter()
        .any(|local| local.scale.cmpeq(Vec3::ZERO).any())
    {
        return Err(ReparentError::SingularParent);
    }
    let base = compose_chain(chain);
    if base.matrix.determinant() == 0.0 {
        return Err(ReparentError::SingularParent);
    }
    let inverse = base.matrix.inverse();
    if !inverse.is_finite() {
        return Err(ReparentError::SingularParent);
    }
    let child = compose_chain(live_chain(world, child));
    let matrix = inverse * child.matrix;
    // Orientation fixes the basis. Removing it leaves only signed diagonal scale
    // for a representable TRS, including mirrored and collapsed child axes.
    let rotation = (base.orientation.inverse() * child.orientation).normalize();
    let axes = Mat4::from_quat(rotation.inverse()) * matrix;
    let local = LocalTransform {
        translation: matrix.w_axis.truncate(),
        rotation,
        scale: Vec3::new(axes.x_axis.x, axes.y_axis.y, axes.z_axis.z),
    };
    let rebuilt = local.pose().matrix;
    if !matches_matrix(rebuilt, matrix) || !matches_matrix(base.matrix * rebuilt, child.matrix) {
        return Err(ReparentError::Unrepresentable);
    }
    Ok(local)
}

/// Reparent or detach using live inputs, including unpublished edits.
///
/// A successful edit changes the edge and local pose immediately. Systems can
/// defer the whole operation with [`engine_ecs::Commands::edit`] so it sees
/// preceding queued edits. The app publishes [`WorldTransform`] at the end of
/// each fixed step, before the next catch-up step. On a bare world call
/// [`publish_transforms`] once after the batch.
pub fn reparent(
    world: &mut World,
    child: Entity,
    parent: Option<Entity>,
    policy: ReparentPolicy,
) -> Result<(), ReparentError> {
    for id in [Some(child), parent].into_iter().flatten() {
        if !world.contains(id) {
            return Err(ReparentError::Relation(RelationError::StaleEntity(id)));
        }
    }
    if world.get::<LocalTransform>(child).is_none() {
        return Err(ReparentError::MissingLocal);
    }
    let old = world.relation_targets::<ChildOf>(child).next();
    if old == parent {
        return Ok(());
    }
    let replacement = match policy {
        ReparentPolicy::KeepLocal => None,
        ReparentPolicy::KeepWorld => Some(relative_pose(world, child, parent)?),
    };
    if let Some(id) = parent {
        world
            .add_relation::<ChildOf>(child, id)
            .map_err(ReparentError::Relation)?;
    } else if let Some(id) = old {
        world.remove_relation::<ChildOf>(child, id);
    }
    if let Some(local) = replacement {
        *world.get_mut::<LocalTransform>(child).unwrap() = local;
    }
    Ok(())
}
