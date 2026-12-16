//! The physics integration module of the pragma engine (DECISIONS.md #2).
//!
//! [`PhysicsModule`] (`"pragma.physics"`) runs Physis (pragma.component-physics, the reworked
//! Rapier fork) over the world's entities:
//!
//! - an entity with a [`RigidBody`], a [`Collider`] and a `Transform` becomes a body with one
//!   collider, created at the entity's pose; an entity that loses them or is despawned leaves the
//!   simulation;
//! - every `FixedUpdate` step (an exclusive step) runs **one** simulation step of the fixed
//!   `dt`, then writes the poses of dynamic bodies back into their `Transform`s, so the
//!   transform propagation at the end of `PostUpdate` and the renderer's `Extract` see them in
//!   the same frame; a pose a game writes into the `Transform` of a body (a teleport) is moved
//!   into the simulation before the next step;
//! - in `PostUpdate` the colliders and the contact points are drawn into [`DebugDraw`] on
//!   [`DebugLayer::PHYSICS_COLLIDERS`](pragma_engine_core::DebugLayer::PHYSICS_COLLIDERS) and
//!   [`DebugLayer::PHYSICS_CONTACTS`](pragma_engine_core::DebugLayer::PHYSICS_CONTACTS), every frame,
//!   paused or not.
//!
//! ```
//! use pragma_engine_physics::{Collider, PhysicsModule, PhysicsStats, RigidBody};
//! use pragma_engine_core::pragma_runtime::transform::Transform;
//! use pragma_engine_core::pragma_math::{Quat, Vec3};
//! use pragma_engine_core::pragma_runtime::prelude::*;
//! use std::time::Duration;
//!
//! let mut app = App::builder(AppConfig::default().with_workers(1))?
//!     .module(PhysicsModule::default())?
//!     .build()?;
//! app.start()?;
//! let world = app.world_mut();
//! let pose = Transform { translation: Vec3::new(0.0, 5.0, 0.0), rotation: Quat::IDENTITY, scale: Vec3::ONE };
//! let ball = world.spawn_bundle((RigidBody::dynamic(), Collider::ball(0.5), pose))?;
//!
//! // One second at 60 Hz: the ball falls.
//! app.run(HeadlessRunner::frames(60).with_fixed_delta(Duration::from_nanos(16_666_667)))?;
//! let y = app.world().get::<Transform>(ball).map(|t| t.translation.y).ok_or("no transform")?;
//! assert!(y < 1.0);
//! assert_eq!(app.world().resource::<PhysicsStats>().map(|s| s.bodies), Some(1));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
#![forbid(unsafe_code)]

mod components;
mod sim;

use pragma_engine_core::DebugDraw;
use pragma_engine_core::pragma_runtime::prelude::{
    BuildCx, Dependency, Module, Phase, RuntimeError, ThreadPool, World,
};
use pragma_engine_core::pragma_runtime::reflect::TypeRegistry;

pub use components::{BodyKind, Collider, ColliderShape, RigidBody};
pub use rapier3d;
pub use sim::{PhysicsDebugColors, PhysicsSettings, PhysicsStats, PhysicsWorld};

/// The module's name.
pub const NAME: &str = "pragma.physics";

/// The physics integration module. See the [crate docs](crate).
#[derive(Debug, Default)]
pub struct PhysicsModule {
    settings: PhysicsSettings,
}

impl PhysicsModule {
    /// The module with `settings`.
    #[must_use]
    pub fn new(settings: PhysicsSettings) -> Self {
        Self { settings }
    }
}

impl Module for PhysicsModule {
    fn name(&self) -> &'static str {
        NAME
    }

    fn dependencies(&self) -> &[Dependency] {
        // Poses are written into `Transform`s, which the transform module propagates.
        const DEPENDENCIES: &[Dependency] = &[Dependency::optional("pragma.transform")];
        DEPENDENCIES
    }

    fn build(&mut self, cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        let world = cx.world();
        if !world.contains_resource::<DebugDraw>() {
            world.insert_resource(DebugDraw::default());
        }
        world.insert_resource(PhysicsWorld::new(self.settings));
        world.insert_resource(PhysicsStats::default());
        // The editor's inspector and scenes reach the components by their stable names.
        TypeRegistry::update(world, |r| {
            r.register::<BodyKind>()?;
            r.register::<ColliderShape>()?;
            r.register_component::<RigidBody>()?;
            r.register_component::<Collider>()
        })?;
        let mut scratch = sim::Scratch::default();
        cx.add_exclusive_step(
            Phase::FixedUpdate,
            "step",
            move |world: &mut World, _: &ThreadPool| sim::step(world, &mut scratch),
        )?;
        cx.add_system(Phase::PostUpdate, "debug_draw", sim::debug_draw)?;
        Ok(())
    }
}
