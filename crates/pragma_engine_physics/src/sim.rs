//! The simulation as a world resource, its step and its debug drawing.

use std::collections::BTreeMap;

use pragma_engine_core::pragma_ecs::{EcsError, Entity, Query, Res, ResMut};
use pragma_engine_core::pragma_math::{DVec3, Quat, Vec3};
use pragma_engine_core::pragma_runtime::prelude::{FixedTime, RuntimeError, World};
use pragma_engine_core::pragma_runtime::transform::Transform;
use pragma_engine_core::{DebugColor, DebugDraw, DebugLayer};
use rapier3d::math::{Pose, Rotation, Vector};
use rapier3d::prelude::{ColliderBuilder, RigidBodyBuilder, RigidBodyHandle, RigidBodyType};

use crate::components::{BodyKind, Collider, ColliderShape, RigidBody};

/// The colors of the physics debug drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicsDebugColors {
    /// Colliders of awake dynamic bodies.
    pub dynamic: DebugColor,
    /// Colliders of sleeping dynamic bodies.
    pub sleeping: DebugColor,
    /// Colliders of fixed bodies.
    pub fixed: DebugColor,
    /// Colliders of kinematic bodies.
    pub kinematic: DebugColor,
    /// Contact points.
    pub contact: DebugColor,
    /// Contact normals.
    pub normal: DebugColor,
}

impl Default for PhysicsDebugColors {
    fn default() -> Self {
        Self {
            dynamic: DebugColor::rgb(0.2, 1.0, 0.3),
            sleeping: DebugColor::rgb(0.2, 0.45, 1.0),
            fixed: DebugColor::rgb(0.75, 0.75, 0.75),
            kinematic: DebugColor::MAGENTA,
            contact: DebugColor::RED,
            normal: DebugColor::YELLOW,
        }
    }
}

/// The settings of the simulation.
///
/// ```
/// use pragma_engine_physics::PhysicsSettings;
/// use pragma_engine_core::pragma_math::Vec3;
///
/// let moon = PhysicsSettings::default().with_gravity(Vec3::new(0.0, -1.62, 0.0));
/// assert_eq!(moon.gravity.y, -1.62);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicsSettings {
    /// The gravity in m/s².
    pub gravity: Vec3,
    /// The colors of the debug drawing.
    pub colors: PhysicsDebugColors,
    /// The length of a drawn contact normal, in metres.
    pub normal_length: f32,
}

impl Default for PhysicsSettings {
    fn default() -> Self {
        Self {
            gravity: Vec3::new(0.0, -9.81, 0.0),
            colors: PhysicsDebugColors::default(),
            normal_length: 0.3,
        }
    }
}

impl PhysicsSettings {
    /// With `gravity`.
    #[must_use]
    pub const fn with_gravity(mut self, gravity: Vec3) -> Self {
        self.gravity = gravity;
        self
    }
}

/// What the simulation did: a world resource, updated after every step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PhysicsStats {
    /// Steps since the start.
    pub steps: u64,
    /// Bodies in the simulation.
    pub bodies: usize,
    /// Contact points after the last step.
    pub contacts: usize,
    /// Bodies and colliders disabled by the last step because their state became non-finite.
    pub quarantined: usize,
}

/// An entity's body as the simulation knows it.
#[derive(Debug, Clone, Copy)]
struct Tracked {
    body: RigidBodyHandle,
    spec: (RigidBody, Collider),
    /// The pose the simulation and the `Transform` agree on.
    pose: (Vec3, Quat),
    seen: u64,
}

/// The simulation: Physis's world and the entity → body map. A world resource.
///
/// Games read it for queries through [`rapier`](Self::rapier); bodies are created, moved and
/// removed through the components ([`RigidBody`], [`Collider`], `Transform`).
pub struct PhysicsWorld {
    world: rapier3d::prelude::PhysicsWorld,
    settings: PhysicsSettings,
    tracked: BTreeMap<Entity, Tracked>,
    generation: u64,
}

impl std::fmt::Debug for PhysicsWorld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhysicsWorld")
            .field("bodies", &self.tracked.len())
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

fn vector(v: Vec3) -> Vector {
    Vector::new(v.x, v.y, v.z)
}

fn rotation(q: Quat) -> Rotation {
    Rotation::from_xyzw(q.x, q.y, q.z, q.w)
}

fn pose((translation, rotation_): (Vec3, Quat)) -> Pose {
    Pose::from_parts(vector(translation), rotation(rotation_))
}

fn vec3(v: Vector) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn quat(q: Rotation) -> Quat {
    Quat::from_xyzw(q.x, q.y, q.z, q.w)
}

fn dvec3(v: Vector) -> DVec3 {
    DVec3::new(f64::from(v.x), f64::from(v.y), f64::from(v.z))
}

impl PhysicsWorld {
    pub(crate) fn new(settings: PhysicsSettings) -> Self {
        let mut world = rapier3d::prelude::PhysicsWorld::new();
        world.gravity = vector(settings.gravity);
        Self {
            world,
            settings,
            tracked: BTreeMap::new(),
            generation: 0,
        }
    }

    /// Physis's world, for queries (rays, shapes, contacts).
    #[must_use]
    pub fn rapier(&self) -> &rapier3d::prelude::PhysicsWorld {
        &self.world
    }

    /// The settings.
    #[must_use]
    pub const fn settings(&self) -> &PhysicsSettings {
        &self.settings
    }

    /// The body of `entity`, if it is in the simulation.
    #[must_use]
    pub fn body(&self, entity: Entity) -> Option<RigidBodyHandle> {
        self.tracked.get(&entity).map(|t| t.body)
    }

    /// The number of bodies.
    #[must_use]
    pub fn len(&self) -> usize {
        self.tracked.len()
    }

    /// Whether there is no body.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tracked.is_empty()
    }

    fn insert(&mut self, item: &Item) -> Tracked {
        let (body, collider) = (item.body, item.collider);
        let builder = match body.kind {
            BodyKind::Dynamic => RigidBodyBuilder::dynamic(),
            BodyKind::Fixed => RigidBodyBuilder::fixed(),
            BodyKind::Kinematic => RigidBodyBuilder::kinematic_position_based(),
        }
        .pose(pose(item.pose))
        .linear_damping(body.linear_damping)
        .angular_damping(body.angular_damping)
        .ccd_enabled(body.ccd);
        let shape = match collider.shape {
            ColliderShape::Cuboid { half_extents: h } => ColliderBuilder::cuboid(h.x, h.y, h.z),
            ColliderShape::Ball { radius } => ColliderBuilder::ball(radius),
            ColliderShape::Capsule {
                half_height,
                radius,
            } => ColliderBuilder::capsule_y(half_height, radius),
        }
        .friction(collider.friction)
        .restitution(collider.restitution)
        .density(collider.density);
        let (body_handle, _) = self.world.insert(builder, shape);
        Tracked {
            body: body_handle,
            spec: (body, collider),
            pose: item.pose,
            seen: self.generation,
        }
    }

    /// Brings the simulation in line with the entities.
    fn sync(&mut self, items: &[Item]) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        for item in items {
            let tracked = self.tracked.get(&item.entity).copied();
            match tracked {
                Some(mut tracked) if tracked.spec == (item.body, item.collider) => {
                    tracked.seen = generation;
                    if tracked.pose != item.pose {
                        // Moved by the game: a teleport, or a kinematic target.
                        if let Some(body) = self.world.bodies.get_mut(tracked.body) {
                            if item.body.kind == BodyKind::Kinematic {
                                body.set_next_kinematic_position(pose(item.pose));
                            } else {
                                body.set_position(pose(item.pose), true);
                            }
                        }
                        tracked.pose = item.pose;
                    }
                    self.tracked.insert(item.entity, tracked);
                }
                Some(tracked) => {
                    // The body or the collider changed: rebuild it.
                    self.world.remove_body(tracked.body);
                    let tracked = self.insert(item);
                    self.tracked.insert(item.entity, tracked);
                }
                None => {
                    let tracked = self.insert(item);
                    self.tracked.insert(item.entity, tracked);
                }
            }
        }
        let world = &mut self.world;
        self.tracked.retain(|_, tracked| {
            let alive = tracked.seen == generation;
            if !alive {
                world.remove_body(tracked.body);
            }
            alive
        });
    }

    /// One step of `dt` seconds; the new poses of dynamic bodies go to `poses`.
    fn step(&mut self, dt: f32, poses: &mut Vec<(Entity, Vec3, Quat)>) {
        self.world.integration_parameters.dt = dt;
        self.world.step();
        poses.clear();
        for (entity, tracked) in &mut self.tracked {
            if tracked.spec.0.kind != BodyKind::Dynamic {
                continue;
            }
            let Some(body) = self.world.bodies.get(tracked.body) else {
                continue;
            };
            let new = (vec3(body.translation()), quat(*body.rotation()));
            if new != tracked.pose {
                tracked.pose = new;
                poses.push((*entity, new.0, new.1));
            }
        }
    }

    fn contacts(&self) -> usize {
        self.world
            .contact_pairs()
            .filter(|pair| pair.has_any_active_contact())
            .flat_map(|pair| pair.manifolds().iter())
            .map(|manifold| manifold.points.len())
            .sum()
    }
}

/// An entity's physics components, gathered before the step.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Item {
    entity: Entity,
    body: RigidBody,
    collider: Collider,
    pose: (Vec3, Quat),
}

type Bodies = Query<(
    Entity,
    &'static RigidBody,
    &'static Collider,
    &'static Transform,
)>;

/// The step's buffers, reused from step to step.
#[derive(Debug, Default)]
pub(crate) struct Scratch {
    query: Option<Bodies>,
    items: Vec<Item>,
    poses: Vec<(Entity, Vec3, Quat)>,
}

fn missing(what: &str) -> RuntimeError {
    RuntimeError::custom(format_args!("pragma.physics: the world has no {what}"))
}

/// The `FixedUpdate` step: entities into the simulation, one step, poses back.
pub(crate) fn step(world: &mut World, scratch: &mut Scratch) -> Result<(), RuntimeError> {
    let dt = world
        .resource::<FixedTime>()
        .map(|time| time.dt_secs())
        .ok_or_else(|| missing("FixedTime"))?;
    let query = match &mut scratch.query {
        Some(query) => query,
        empty => empty.insert(Query::new()?),
    };
    scratch.items.clear();
    for (entity, body, collider, transform) in query.iter(world)? {
        scratch
            .items
            .try_reserve(1)
            .map_err(|_| RuntimeError::OutOfMemory {
                what: "the physics bodies",
            })?;
        scratch.items.push(Item {
            entity,
            body: *body,
            collider: *collider,
            pose: (transform.translation, transform.rotation),
        });
    }
    let stats = {
        let physics = world
            .resource_mut::<PhysicsWorld>()
            .ok_or_else(|| missing("PhysicsWorld"))?;
        physics.sync(&scratch.items);
        physics.step(dt, &mut scratch.poses);
        let quarantine = physics.world.quarantine();
        let quarantined = quarantine
            .bodies()
            .len()
            .saturating_add(quarantine.colliders().len());
        (physics.len(), physics.contacts(), quarantined)
    };
    for &(entity, translation, rotation) in &scratch.poses {
        if let Some(transform) = world.get_mut::<Transform>(entity) {
            transform.translation = translation;
            transform.rotation = rotation;
        }
    }
    if let Some(out) = world.resource_mut::<PhysicsStats>() {
        out.steps = out.steps.saturating_add(1);
        (out.bodies, out.contacts, out.quarantined) = stats;
    }
    Ok(())
}

/// The `PostUpdate` system: colliders and contacts into `DebugDraw`, every frame.
pub(crate) fn debug_draw(
    physics: Res<PhysicsWorld>,
    mut draw: ResMut<DebugDraw>,
) -> Result<(), EcsError> {
    let colors = physics.settings.colors;
    let world = &physics.world;
    if draw.is_shown(DebugLayer::PHYSICS_COLLIDERS) {
        for (_, collider) in world.colliders.iter() {
            let body = collider.parent().and_then(|h| world.bodies.get(h));
            let color = match body {
                Some(body) if body.body_type() == RigidBodyType::Fixed => colors.fixed,
                Some(body) if body.is_kinematic() => colors.kinematic,
                Some(body) if body.is_sleeping() => colors.sleeping,
                Some(_) => colors.dynamic,
                None => colors.fixed,
            };
            let position = collider.position();
            let layer = DebugLayer::PHYSICS_COLLIDERS;
            let shape = collider.shape();
            if let Some(cuboid) = shape.as_cuboid() {
                let center = dvec3(position.translation);
                let half = vec3(cuboid.half_extents);
                draw.cuboid(layer, center, half, quat(position.rotation), color);
            } else if let Some(ball) = shape.as_ball() {
                draw.sphere(layer, dvec3(position.translation), ball.radius, color);
            } else if let Some(capsule) = shape.as_capsule() {
                let a = position.transform_point(capsule.segment.a);
                let b = position.transform_point(capsule.segment.b);
                let center = dvec3(a.midpoint(b));
                let half_height = a.distance(b) * 0.5;
                let rotation = quat(position.rotation);
                draw.capsule(layer, center, rotation, half_height, capsule.radius, color);
            }
        }
    }
    if draw.is_shown(DebugLayer::PHYSICS_CONTACTS) {
        let layer = DebugLayer::PHYSICS_CONTACTS;
        let length = physics.settings.normal_length;
        for pair in world.contact_pairs() {
            if !pair.has_any_active_contact() {
                continue;
            }
            let Some(collider) = world.colliders.get(pair.collider1) else {
                continue;
            };
            let position = collider.position();
            for manifold in pair.manifolds() {
                let normal = manifold.data.normal;
                for point in &manifold.points {
                    if point.dist > 0.0 {
                        continue;
                    }
                    let at = position.transform_point(point.local_p1);
                    draw.sphere(layer, dvec3(at), 0.03, colors.contact);
                    draw.arrow(
                        layer,
                        dvec3(at),
                        dvec3(normal.mul_add(Vector::splat(length), at)),
                        colors.normal,
                    );
                }
            }
        }
    }
    Ok(())
}
