//! The module on the null backend: entities become instances, debug shapes are drawn in the
//! frame that recorded them, despawned entities leave the scene.

use pragma_engine_core::pragma_ecs::{EcsError, Res, ResMut};
use pragma_engine_core::pragma_math::{DVec3, Vec3};
use pragma_engine_core::pragma_runtime::prelude::*;
use pragma_engine_core::pragma_runtime::transform::{Transform, TransformModule};
use pragma_engine_core::{DebugColor, DebugDraw, DebugLayer};
use pragma_engine_renderer::pragma_renderer::core::{LinearRgba, MaterialDesc, MeshData};
use pragma_engine_renderer::{
    Camera3d, Mesh3d, RenderAssets, RenderBackend, RenderConfig, RenderModule, RenderStats,
};

/// The frame in which the test system drew its line.
#[derive(Debug, Default)]
struct Drawn(Option<u64>);

/// Draws one line in the first frame only.
fn draw_once(
    time: Res<FrameTime>,
    mut drawn: ResMut<Drawn>,
    mut draw: ResMut<DebugDraw>,
) -> Result<(), EcsError> {
    if drawn.0.is_none() {
        drawn.0 = Some(time.frame.get());
        draw.line(
            DebugLayer::DEFAULT,
            DVec3::ZERO,
            DVec3::new(0.0, 1.0, 0.0),
            DebugColor::GREEN,
        );
    }
    Ok(())
}

struct Probe;

impl Module for Probe {
    fn name(&self) -> &'static str {
        "test.probe"
    }

    fn dependencies(&self) -> &[Dependency] {
        const DEPENDENCIES: &[Dependency] = &[Dependency::required(pragma_engine_renderer::NAME)];
        DEPENDENCIES
    }

    fn build(&mut self, cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        cx.world().insert_resource(Drawn::default());
        cx.add_system(Phase::Update, "draw_once", draw_once)?;
        Ok(())
    }
}

fn app() -> Result<App, RuntimeError> {
    let config = RenderConfig::new(RenderBackend::Null {
        width: 64,
        height: 48,
    });
    let mut app = App::builder(AppConfig::default().with_workers(2))?
        .module(TransformModule::default())?
        .module(RenderModule::new(config))?
        .module(Probe)?
        .build()?;
    app.start()?;
    Ok(app)
}

fn frames(app: &mut App, n: u64) -> Result<(), RuntimeError> {
    // `Runner::run` keeps the app running (`App::run` would stop it).
    HeadlessRunner::frames(n)
        .with_fixed_delta(std::time::Duration::from_millis(16))
        .run(app)?;
    Ok(())
}

#[test]
fn a_line_appears_in_the_frame_that_drew_it() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = app()?;
    app.world_mut()
        .spawn_bundle((Camera3d::default(), Transform::from_xyz(0.0, 0.5, 3.0)))?;
    // The report of a frame reaches `RenderStats` two frames later.
    frames(&mut app, 3)?;
    let drawn = app
        .world()
        .resource::<Drawn>()
        .and_then(|d| d.0)
        .ok_or("not drawn")?;
    let stats = app.world().resource::<RenderStats>().ok_or("no stats")?;
    let report = stats.last.as_ref().ok_or("no report")?;
    assert_eq!(
        report.frame, drawn,
        "the report is that of the drawing frame"
    );
    assert!(report.presented());
    assert!(report.counters.debug_lines > 0, "{:?}", report.counters);
    Ok(())
}

#[test]
fn entities_become_instances_and_leave_with_the_entity() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = app()?;
    let (mesh, material) = {
        let assets = app
            .world_mut()
            .resource_mut::<RenderAssets>()
            .ok_or("no assets")?;
        let triangle = MeshData::new(vec![Vec3::ZERO, Vec3::X, Vec3::Y], vec![0, 1, 2])?;
        let commands = assets.commands();
        (
            commands.add_mesh(triangle),
            commands.add_material(MaterialDesc::lit(LinearRgba::rgb(1.0, 0.0, 0.0))),
        )
    };
    let world = app.world_mut();
    world.spawn_bundle((Camera3d::default(), Transform::from_xyz(0.0, 0.0, 5.0)))?;
    let a = world.spawn_bundle((Mesh3d::new(mesh, material), Transform::IDENTITY))?;
    world.spawn_bundle((
        Mesh3d::new(mesh, material),
        Transform::from_xyz(2.0, 0.0, 0.0),
    ))?;
    frames(&mut app, 4)?;
    let instances = |app: &App| {
        app.world()
            .resource::<RenderStats>()
            .and_then(|s| s.last.as_ref().map(|r| r.counters.instances))
    };
    assert_eq!(instances(&app), Some(2));

    app.world_mut().despawn(a)?;
    frames(&mut app, 4)?;
    assert_eq!(instances(&app), Some(1));
    let stats = app.world().resource::<RenderStats>().ok_or("no stats")?;
    assert_eq!(stats.skipped, 0);
    assert_eq!(app.report().map(|r| r.totals.faults), Some(0));
    Ok(())
}
