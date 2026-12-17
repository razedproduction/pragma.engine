//! The viewport contract over the renderer's null backend: the render texture follows the
//! viewport, picks go through the renderer and come back answered.
//!
//! The null backend executes clears and copies, not draws, so its picks see the background
//! only; the entity under the pixel on a real GPU is checked by `pragma-editor --demo` (CI's
//! media job: WARP, lavapipe).

use std::time::Duration;

use pragma_editor::core::pragma_ecs::Entity;
use pragma_editor::core::pragma_math::{Quat, Vec3};
use pragma_editor::core::pragma_runtime::prelude::*;
use pragma_editor::core::{
    CameraView, Overlay, OverlayColor, OverlayLine, PickPoll, ViewportError, ViewportHost,
    ViewportId, ViewportSize,
};
use pragma_editor::{Editor, EditorModule, EditorResource};
use pragma_engine_editor::{EditorUiModule, RenderHost, ViewportHosts};
use pragma_engine_renderer::pragma_renderer::core::{LinearRgba, MaterialDesc, MeshData};
use pragma_engine_renderer::{
    Mesh3d, RenderAssets, RenderBackend, RenderConfig, RenderModule, RenderPicks, RenderStats,
};
use pragma_engine_ui::{UiExternals, UiModule};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn app() -> Result<App> {
    let render = RenderConfig::new(RenderBackend::Null {
        width: 320,
        height: 200,
    });
    Ok(App::builder(AppConfig::default().with_workers(1))?
        .module(TransformModule::default())?
        .module(RenderModule::new(render))?
        .module(UiModule::new())?
        .module(EditorModule::new(Editor::new()))?
        .module(EditorUiModule::new())?
        .build()?)
}

fn frames(app: &mut App, input: &mut FrameInput, n: u64) -> Result {
    for _ in 0..n {
        input.now = input.now.saturating_add(Duration::from_millis(16));
        app.frame(input)?;
        input.clear();
    }
    Ok(())
}

/// A big box filling the middle of a camera at +Z looking at the origin.
fn spawn_box(app: &mut App) -> Result<Entity> {
    let world = app.world_mut();
    let assets = world.resource_mut::<RenderAssets>().ok_or("not started")?;
    let s = 1.0;
    let positions = vec![
        Vec3::new(-s, -s, 0.0),
        Vec3::new(s, -s, 0.0),
        Vec3::new(s, s, 0.0),
        Vec3::new(-s, s, 0.0),
    ];
    let quad = MeshData::new(positions, vec![0, 1, 2, 0, 2, 3])?;
    let mesh = assets.commands().add_mesh(quad);
    let material = assets
        .commands()
        .add_material(MaterialDesc::lit(LinearRgba::rgb(1.0, 0.5, 0.0)));
    Ok(world.spawn_bundle((Mesh3d::new(mesh, material), Transform::IDENTITY))?)
}

/// Runs `f` with a host over the world's renderer resources.
fn with_host<T>(app: &mut App, f: impl FnOnce(&mut RenderHost<'_>) -> T) -> Result<T> {
    let world = app.world_mut();
    let mut hosts = world.remove_resource::<ViewportHosts>().ok_or("no hosts")?;
    let mut picks = world.remove_resource::<RenderPicks>().ok_or("no picks")?;
    let out = {
        let mut assets = world.remove_resource::<RenderAssets>().ok_or("no assets")?;
        let mut host = RenderHost::new(world, &mut hosts, assets.commands(), &mut picks);
        let result = f(&mut host);
        world.insert_resource(assets);
        result
    };
    world.insert_resource(hosts);
    world.insert_resource(picks);
    Ok(out)
}

#[test]
fn the_editor_renders_into_a_texture_the_ui_shows() -> Result {
    let mut app = app()?;
    app.start()?;
    let mut input = FrameInput::new();
    frames(&mut app, &mut input, 4)?;
    let world = app.world();
    let texture = world
        .resource::<ViewportHosts>()
        .and_then(|h| h.texture(ViewportId::MAIN))
        .ok_or("no viewport texture")?;
    let mapped = world
        .resource::<UiExternals>()
        .and_then(|e| e.get(Editor::VIEWPORT_TEXTURE));
    assert_eq!(
        mapped,
        Some(pragma_engine_renderer::pragma_renderer::d2::UiTexture::Asset(texture))
    );
    // The editor's viewport size is the panel's, and the render texture follows it.
    let size = world
        .resource::<EditorResource>()
        .map(|e| e.0.viewport_size())
        .ok_or("no editor")?;
    let hosts = world.resource::<ViewportHosts>().ok_or("no hosts")?;
    assert_eq!(hosts.size(ViewportId::MAIN), Some(size));
    assert!(hosts.rendered >= 3);
    drop(hosts);
    let counters = world
        .resource::<RenderStats>()
        .and_then(|s| s.last.as_ref().map(|r| r.counters))
        .ok_or("no report")?;
    assert!(counters.views >= 1, "{counters:?}");
    assert_eq!(app.report().map(|r| r.totals.faults), Some(0));
    app.stop()?;
    Ok(())
}

#[test]
fn picks_go_through_the_renderer_and_answer_once() -> Result {
    let mut app = app()?;
    app.start()?;
    let target = spawn_box(&mut app)?;
    assert!(app.world().contains(target));
    let mut input = FrameInput::new();
    let camera = CameraView::new(Vec3::new(0.0, 0.0, 3.0), Quat::IDENTITY);
    let size = ViewportSize::new(64, 48);
    let mut overlay = Overlay::default();
    pragma_editor::core::pragma_runtime::scene::assign_scene_ids(app.world_mut())?;
    overlay.selected.push(
        *app.world()
            .get::<pragma_editor::core::SceneId>(target)
            .ok_or("missing id")?,
    );
    overlay.lines.push(OverlayLine::new(
        Vec3::ZERO,
        Vec3::X,
        OverlayColor::X_AXIS,
        true,
    ));
    // A viewport of its own (not the editor's), rendered every frame.
    let view = ViewportId(7);
    with_host(&mut app, |h| h.render(view, size, &camera, &overlay))??;
    frames(&mut app, &mut input, 2)?;
    let (center, corner) = with_host(&mut app, |h| {
        (h.request_pick(view, 32, 24), h.request_pick(view, 1, 1))
    })?;
    let (center, corner) = (center?, corner?);
    assert_eq!(
        with_host(&mut app, |h| h.request_pick(view, 64, 0))?,
        Err(ViewportError::OutOfBounds { x: 64, y: 0 })
    );
    assert_eq!(
        with_host(&mut app, |h| h.request_pick(ViewportId(9), 0, 0))?,
        Err(ViewportError::UnknownViewport(ViewportId(9)))
    );
    let mut answers = (None, None);
    for _ in 0..8 {
        with_host(&mut app, |h| h.render(view, size, &camera, &overlay))??;
        frames(&mut app, &mut input, 1)?;
        with_host(&mut app, |h| {
            for (ticket, slot) in [(center, &mut answers.0), (corner, &mut answers.1)] {
                if slot.is_some() {
                    continue;
                }
                match h.poll_pick(ticket) {
                    PickPoll::Pending => {}
                    other => *slot = Some(other),
                }
            }
        })?;
    }
    // Both answered (the null backend draws nothing: the background).
    assert_eq!(answers.0, Some(PickPoll::Ready(None)));
    assert_eq!(answers.1, Some(PickPoll::Ready(None)));
    let picks = app
        .world()
        .resource::<RenderPicks>()
        .map(|p| (p.answered, p.pending()));
    assert_eq!(picks, Some((2, 0)));
    // A ready answer is returned once.
    assert_eq!(
        with_host(&mut app, |h| h.poll_pick(center))?,
        PickPoll::Lost
    );
    assert_eq!(app.report().map(|r| r.totals.faults), Some(0));
    app.stop()?;
    Ok(())
}
