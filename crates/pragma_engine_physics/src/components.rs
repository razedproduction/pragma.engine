//! The components a game puts on entities.

use pragma_engine_core::pragma_math::Vec3;

/// How a body moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BodyKind {
    /// Moved by forces, gravity and contacts; its pose is written back into the `Transform`.
    Dynamic,
    /// Never moves (the ground, walls); a `Transform` the game changes moves it.
    Fixed,
    /// Moved by the game through its `Transform`; pushes dynamic bodies, is not pushed.
    Kinematic,
}

/// A rigid body: with a [`Collider`] and a `Transform` on the same entity, the entity takes part
/// in the simulation.
///
/// ```
/// use pragma_engine_physics::{BodyKind, RigidBody};
///
/// let crate_body = RigidBody::dynamic().with_damping(0.1, 0.1);
/// assert_eq!(crate_body.kind, BodyKind::Dynamic);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RigidBody {
    /// How it moves.
    pub kind: BodyKind,
    /// Linear velocity damping (per second).
    pub linear_damping: f32,
    /// Angular velocity damping (per second).
    pub angular_damping: f32,
    /// Continuous collision detection, for fast small bodies.
    pub ccd: bool,
}

impl RigidBody {
    /// A body of `kind` without damping or CCD.
    #[must_use]
    pub const fn new(kind: BodyKind) -> Self {
        Self {
            kind,
            linear_damping: 0.0,
            angular_damping: 0.0,
            ccd: false,
        }
    }

    /// A dynamic body.
    #[must_use]
    pub const fn dynamic() -> Self {
        Self::new(BodyKind::Dynamic)
    }

    /// A fixed body.
    #[must_use]
    pub const fn fixed() -> Self {
        Self::new(BodyKind::Fixed)
    }

    /// A kinematic body.
    #[must_use]
    pub const fn kinematic() -> Self {
        Self::new(BodyKind::Kinematic)
    }

    /// With linear and angular damping.
    #[must_use]
    pub const fn with_damping(mut self, linear: f32, angular: f32) -> Self {
        self.linear_damping = linear;
        self.angular_damping = angular;
        self
    }
}

/// The shape of a [`Collider`], in the body's local space (the `Transform`'s scale is not
/// applied).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum ColliderShape {
    /// A box.
    Cuboid {
        /// Half the size along each axis.
        half_extents: Vec3,
    },
    /// A sphere.
    Ball {
        /// The radius.
        radius: f32,
    },
    /// A capsule along the local `y` axis.
    Capsule {
        /// Half the distance between the centers of the hemispheres.
        half_height: f32,
        /// The radius.
        radius: f32,
    },
}

/// A collider: the shape and the surface of a [`RigidBody`] on the same entity.
///
/// ```
/// use pragma_engine_physics::{Collider, ColliderShape};
/// use pragma_engine_core::pragma_math::Vec3;
///
/// let floor = Collider::cuboid(Vec3::new(20.0, 0.1, 20.0)).with_friction(0.8);
/// assert_eq!(floor.friction, 0.8);
/// assert!(matches!(Collider::ball(0.5).shape, ColliderShape::Ball { .. }));
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Collider {
    /// The shape.
    pub shape: ColliderShape,
    /// The friction coefficient.
    pub friction: f32,
    /// The restitution (bounciness), 0 to 1.
    pub restitution: f32,
    /// The density in kg/m³ (the body's mass follows from it).
    pub density: f32,
}

impl Collider {
    /// A collider of `shape` with friction 0.5, no restitution and density 1.
    #[must_use]
    pub const fn new(shape: ColliderShape) -> Self {
        Self {
            shape,
            friction: 0.5,
            restitution: 0.0,
            density: 1.0,
        }
    }

    /// A box with `half_extents`.
    #[must_use]
    pub const fn cuboid(half_extents: Vec3) -> Self {
        Self::new(ColliderShape::Cuboid { half_extents })
    }

    /// A sphere of `radius`.
    #[must_use]
    pub const fn ball(radius: f32) -> Self {
        Self::new(ColliderShape::Ball { radius })
    }

    /// A capsule along `y`.
    #[must_use]
    pub const fn capsule(half_height: f32, radius: f32) -> Self {
        Self::new(ColliderShape::Capsule {
            half_height,
            radius,
        })
    }

    /// With `friction`.
    #[must_use]
    pub const fn with_friction(mut self, friction: f32) -> Self {
        self.friction = friction;
        self
    }

    /// With `restitution`.
    #[must_use]
    pub const fn with_restitution(mut self, restitution: f32) -> Self {
        self.restitution = restitution;
        self
    }

    /// With `density`.
    #[must_use]
    pub const fn with_density(mut self, density: f32) -> Self {
        self.density = density;
        self
    }
}
