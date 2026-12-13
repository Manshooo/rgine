use engine_core::glam::{Mat3, Mat4, Quat, Vec3, Vec4};
use engine_scene::{
    PrimitiveShape,
    project::{ColliderGeometry, ProjectCollider},
};

use crate::{Collider, ColliderShape, PhysicsPose};

/// Full thickness of a plane slab in world units, centered on the XZ surface.
pub const PLANE_THICKNESS: f32 = 0.01;

/// Derive a standalone collider from the complete local-to-world matrix.
/// Reflections preserve these symmetric shapes. Shear, collapsed dimensions,
/// ellipsoids and elliptical cylinders cannot be represented. For a body at
/// the returned pose pass an identity offset to [Collider::from_project].
pub fn primitive_collider(
    shape: PrimitiveShape,
    world: Mat4,
    sensor: bool,
) -> Result<(ProjectCollider, PhysicsPose), &'static str> {
    if !world.is_finite() || world.row(3) != Vec4::W {
        return Err("primitive collider requires a finite affine transform");
    }
    let mut axes = [world.x_axis, world.y_axis, world.z_axis].map(|v| v.truncate());
    // Squaring in f32 can overflow or underflow even for valid axis lengths.
    let scale = axes.map(|axis| axis.as_dvec3().length() as f32);
    for (axis, length) in axes.iter_mut().zip(scale) {
        if !(length * 0.5).is_normal() {
            return Err("primitive collider scale is zero or outside the representable range");
        }
        *axis /= length;
    }
    const EPS: f32 = 1e-5;
    let [mut x, y, z] = axes;
    if [x.dot(y), y.dot(z), z.dot(x)].iter().any(|v| v.abs() > EPS) {
        return Err("primitive collider cannot represent inherited shear");
    }
    if x.cross(y).dot(z) < 0.0 {
        x = -x;
    }
    let pose = PhysicsPose {
        translation: world.w_axis.truncate(),
        rotation: Quat::from_mat3(&Mat3::from_cols(x, y, z)).normalize(),
    };
    let [a, b, c] = scale.map(|s| s * 0.5);
    let equal = |u: f32, v: f32| (u - v).abs() <= EPS * u.max(v);
    let geometry = match shape {
        PrimitiveShape::Cube => ColliderGeometry::Box {
            half_extents: [a, b, c],
        },
        PrimitiveShape::Plane => ColliderGeometry::Box {
            half_extents: [a, PLANE_THICKNESS * 0.5, c],
        },
        PrimitiveShape::Sphere if equal(a, b) && equal(a, c) => {
            ColliderGeometry::Sphere { radius: a }
        }
        PrimitiveShape::Sphere => return Err("sphere collider requires uniform world scale"),
        PrimitiveShape::Cylinder if equal(a, c) => ColliderGeometry::CylinderY {
            half_height: b,
            radius: a,
        },
        PrimitiveShape::Cylinder => {
            return Err("cylinder collider requires equal world X and Z scales");
        }
    };
    Ok((ProjectCollider { geometry, sensor }, pose))
}

impl Collider {
    /// Validate baked world dimensions and a world or body-relative pose
    /// before constructing the physics component. No scale is applied here.
    pub fn from_project(data: ProjectCollider, pose: PhysicsPose) -> Result<Self, &'static str> {
        if !pose.translation.is_finite()
            || !pose.rotation.is_finite()
            || !pose.rotation.is_normalized()
        {
            return Err("invalid collider pose");
        }
        let shape = match data.geometry {
            ColliderGeometry::Box { half_extents } => {
                ColliderShape::Cuboid(Vec3::from(half_extents))
            }
            ColliderGeometry::Sphere { radius } => ColliderShape::Sphere(radius),
            ColliderGeometry::CylinderY {
                half_height,
                radius,
            } => ColliderShape::CylinderY {
                half_height,
                radius,
            },
        };
        if !shape
            .dimensions()
            .to_array()
            .into_iter()
            .all(|v| v.is_normal() && v > 0.0 && (v * 2.0).is_finite())
        {
            return Err("invalid collider dimensions");
        }
        Ok(Self::new(shape, pose, data.sensor))
    }

    /// Installed geometry in world units.
    pub fn shape(&self) -> ColliderShape {
        self.shape
    }

    /// Whether contacts only report overlaps.
    pub fn is_sensor(&self) -> bool {
        self.sensor
    }

    /// Standalone world pose or offset from a rigid body.
    pub fn pose(&self) -> PhysicsPose {
        self.pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PrimitiveShape::*;

    #[test]
    fn rejects_collapsed_unsupported_and_sheared_shapes() {
        for value in [
            0.,
            f32::NAN,
            f32::INFINITY,
            f32::from_bits(1),
            f32::MIN_POSITIVE,
        ] {
            for shape in [Cube, Plane, Cylinder, Sphere] {
                assert!(
                    primitive_collider(shape, Mat4::from_scale(Vec3::new(1., value, 1.)), false)
                        .is_err()
                );
            }
        }
        let parent = Mat4::from_scale(Vec3::new(2., 3., 4.));
        for shape in [Cylinder, Sphere] {
            assert!(primitive_collider(shape, parent, false).is_err());
        }
        let shear = parent * Mat4::from_rotation_y(0.5);
        assert!(
            primitive_collider(Cube, shear, false)
                .unwrap_err()
                .contains("shear")
        );
        let mut overflow = Mat4::IDENTITY;
        overflow.x_axis = Vec4::new(f32::MAX, f32::MAX, 0., 0.);
        assert!(primitive_collider(Cube, overflow, false).is_err());
        let mut perspective = Mat4::IDENTITY;
        perspective.z_axis.w = 1.;
        assert!(primitive_collider(Plane, perspective, false).is_err());
    }

    #[test]
    fn rejects_bad_snapshot_dimensions_before_constructor() {
        for bad in [0., -1., f32::INFINITY, f32::NAN, f32::MAX] {
            for geometry in [
                ColliderGeometry::Box {
                    half_extents: [1., bad, 1.],
                },
                ColliderGeometry::Sphere { radius: bad },
                ColliderGeometry::CylinderY {
                    half_height: bad,
                    radius: 1.,
                },
            ] {
                assert!(
                    Collider::from_project(
                        ProjectCollider {
                            geometry,
                            sensor: false
                        },
                        PhysicsPose::default()
                    )
                    .is_err()
                );
            }
        }
    }
}
