//! A stack of boxes falls, settles and is drawn with its colliders and contacts.

use std::time::Duration;

use pragma_engine_core::pragma_math::Vec3;
use pragma_engine_core::pragma_runtime::prelude::*;
use pragma_engine_core::pragma_runtime::transform::{Transform, TransformModule};
use pragma_engine_core::{DebugDraw, DebugLayer, DebugShape};
use pragma_engine_physics::{Collider, PhysicsModule, PhysicsStats, PhysicsWorld, RigidBody};

const STEP: Duration = Duration::from_nanos(16_666_667);

fn app() -> Result<App, RuntimeError> {
    let mut app = App::builder(AppConfig::default().with_workers(2))?
        .module(TransformModule::default())?
        .module(PhysicsModule::default())?
        .build()?;
    app.start()?;
    Ok(app)
}

/// Runs `n` frames of `STEP`, the clock going on from the app's last frame.
fn frames(app: &mut App, n: u64) -> Result<(), RuntimeError> {
    let mut now = app
        .world()
        .resource::<FrameTime>()
        .map_or(Duration::ZERO, |t| t.elapsed);
    HeadlessRunner::frames(n)
        .with_clock(move || {
            now = now.saturating_add(STEP);
            now
        })
        .run(app)?;
    Ok(())
}

fn y(app: &App, entity: Entity) -> f32 {
    app.world()
        .get::<Transform>(entity)
        .map_or(f32::NAN, |t| t.translation.y)
}

#[test]
fn a_stack_of_boxes_falls_and_settles() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = app()?;
    let world = app.world_mut();
    world.spawn_bundle((
        RigidBody::fixed(),
        Collider::cuboid(Vec3::new(10.0, 0.5, 10.0)),
        Transform::from_xyz(0.0, -0.5, 0.0),
    ))?;
    let mut boxes = Vec::new();
    for level in 0..4_u8 {
        let at = Transform::from_xyz(0.0, 1.0 + f32::from(level) * 1.2, 0.0);
        boxes.push(world.spawn_bundle((
            RigidBody::dynamic(),
            Collider::cuboid(Vec3::splat(0.5)),
            at,
        ))?);
    }
    frames(&mut app, 240)?;
    for (level, entity) in boxes.iter().enumerate() {
        let expected = 0.5 + level as f32;
        let got = y(&app, *entity);
        assert!(
            (got - expected).abs() < 0.05,
            "box {level} at {got}, expected {expected}"
        );
    }
    let stats = *app.world().resource::<PhysicsStats>().ok_or("no stats")?;
    assert_eq!(stats.bodies, 5);
    assert_eq!(stats.steps, 240);
    assert!(stats.contacts >= 4 * 4, "{stats:?}");
    assert_eq!(app.report().map(|r| r.totals.faults), Some(0));

    // Every collider and the contacts are drawn on their layers.
    let draw = app.world().resource::<DebugDraw>().ok_or("no debug draw")?;
    let colliders = draw
        .items()
        .iter()
        .filter(|i| i.layer == DebugLayer::PHYSICS_COLLIDERS)
        .filter(|i| matches!(i.shape, DebugShape::Box { .. }))
        .count();
    let contacts = draw
        .items()
        .iter()
        .filter(|i| i.layer == DebugLayer::PHYSICS_CONTACTS)
        .count();
    // Nothing consumes the shapes without a renderer: they are the last frame's and earlier
    // ones', bounded by the list's limit.
    assert!(colliders >= 5, "{colliders}");
    assert!(contacts > 0);
    Ok(())
}

#[test]
fn a_despawned_body_leaves_and_a_teleport_moves_the_body() -> Result<(), Box<dyn std::error::Error>>
{
    let mut app = app()?;
    let world = app.world_mut();
    let ball = world.spawn_bundle((
        RigidBody::dynamic(),
        Collider::ball(0.5),
        Transform::from_xyz(0.0, 10.0, 0.0),
    ))?;
    let other = world.spawn_bundle((
        RigidBody::dynamic(),
        Collider::ball(0.5),
        Transform::from_xyz(5.0, 10.0, 0.0),
    ))?;
    frames(&mut app, 10)?;
    assert!(y(&app, ball) < 10.0);

    // A teleport: the game writes the pose.
    if let Some(transform) = app.world_mut().get_mut::<Transform>(ball) {
        transform.translation = Vec3::new(0.0, 50.0, 0.0);
    }
    frames(&mut app, 1)?;
    let after = y(&app, ball);
    assert!(after > 49.0 && after < 50.0, "{after}");

    app.world_mut().despawn(other)?;
    frames(&mut app, 1)?;
    let physics = app.world().resource::<PhysicsWorld>().ok_or("no physics")?;
    assert_eq!(physics.len(), 1);
    assert!(physics.body(other).is_none());
    Ok(())
}

#[test]
fn a_paused_world_does_not_step() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = app()?;
    app.world_mut().spawn_bundle((
        RigidBody::dynamic(),
        Collider::ball(0.5),
        Transform::from_xyz(0.0, 10.0, 0.0),
    ))?;
    HeadlessRunner::frames(20)
        .with_fixed_delta(STEP)
        .with_input(|frame, input| {
            if frame == 10 {
                input.control.push(ControlEvent::SetPaused(true));
            }
        })
        .run(&mut app)?;
    assert_eq!(
        app.world().resource::<PhysicsStats>().map(|s| s.steps),
        Some(10)
    );
    Ok(())
}
