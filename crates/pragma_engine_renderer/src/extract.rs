//! `Extract`: the world into the renderer's commands.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use pragma_engine_core::pragma_ecs::{EcsError, Entity, EventReader, Res, ResMut, View};
use pragma_engine_core::pragma_math::DVec3;
use pragma_engine_core::pragma_platform::{PlatformEvent, WindowId};
use pragma_engine_core::pragma_runtime::prelude::FrameTime;
use pragma_engine_core::pragma_runtime::transform::GlobalTransform;
use pragma_engine_core::{DebugColor, DebugDraw, DebugItem, DebugShape, WindowState};
use pragma_renderer::core::{
    FrameInput, FrameReport, IdSpace, LargeTransform, LinearRgba, MaterialId, MeshId, RenderTarget,
    SceneCommands, SurfaceId,
};
use pragma_renderer::d3::{
    self, Camera, CameraId, DebugCommands, Grid, MeshInstance, MeshInstanceId, Scene3dCommands,
};

use crate::resources::{
    Camera3d, CapturedFrame, Mesh3d, PickTicket, QueuedPick, RenderAssets, RenderPicks,
    RenderStats, ScreenCapture,
};
use pragma_renderer::core::PickRequest;

/// The render buffer (runtime DECISIONS #11): filled by `Extract`, consumed by the render task.
#[derive(Debug, Default)]
pub(crate) struct RenderFrame {
    // `SceneCommands` is `Send` but not `Sync`; the `Mutex` makes the buffer a resource. It is
    // only reached through `&mut`, so it is never locked.
    commands: Mutex<Option<SceneCommands>>,
    resize: Option<(u32, u32)>,
    input: Option<FrameInput>,
    visible: bool,
    report: Option<FrameReport>,
    /// The window's size in this frame.
    size: (u32, u32),
    /// Whether the render task reads the capture surface back after this frame.
    capture: bool,
    /// The texels read back, for the next `Extract`.
    captured: Option<CapturedFrame>,
    /// Picks for the renderer this frame.
    picks: Vec<QueuedPick>,
    /// The renderer's ids of the picks given to it, for the next `Extract`.
    issued: Vec<(PickTicket, PickRequest)>,
    /// The real time since the frame before: what the waits of a recovery are measured in.
    real_delta: Duration,
    /// Whether the device was recovered in this frame, for the next `Extract`.
    recovered: bool,
}

impl RenderFrame {
    pub(crate) fn real_delta(&self) -> Duration {
        self.real_delta
    }

    pub(crate) fn set_recovered(&mut self) {
        self.recovered = true;
    }

    pub(crate) fn take_commands(&mut self) -> Option<SceneCommands> {
        self.commands
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    pub(crate) fn take_resize(&mut self) -> Option<(u32, u32)> {
        self.resize.take()
    }

    pub(crate) fn input(&self) -> Option<FrameInput> {
        self.input
    }

    pub(crate) fn visible(&self) -> bool {
        self.visible
    }

    pub(crate) fn set_report(&mut self, report: FrameReport) {
        self.report = Some(report);
    }

    /// The frame number of a requested capture.
    pub(crate) fn capture_requested(&self) -> Option<u64> {
        if self.capture {
            self.input.map(|input| input.frame())
        } else {
            None
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        self.size
    }

    pub(crate) fn set_captured(&mut self, captured: CapturedFrame) {
        self.captured = Some(captured);
    }

    pub(crate) fn take_picks(&mut self) -> Vec<QueuedPick> {
        std::mem::take(&mut self.picks)
    }

    pub(crate) fn set_issued(&mut self, issued: Vec<(PickTicket, PickRequest)>) {
        self.issued = issued;
    }
}

/// What the renderer was last told about an entity.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sent<I, V> {
    id: I,
    value: V,
    seen: u64,
}

/// The module's extract state: the entity → renderer object maps and the window.
#[derive(Debug)]
pub(crate) struct ExtractState {
    ids: IdSpace,
    surface: SurfaceId,
    /// The offscreen mirror of the window for captures ([`RenderConfig::with_capture`]).
    ///
    /// [`RenderConfig::with_capture`]: crate::RenderConfig::with_capture
    capture: Option<SurfaceId>,
    window: Option<WindowId>,
    size: (u32, u32),
    minimized: bool,
    occluded: bool,
    generation: u64,
    meshes: BTreeMap<Entity, Sent<MeshInstanceId, MeshInstance>>,
    cameras: BTreeMap<Entity, Sent<CameraId, Camera>>,
    /// The same cameras on the capture surface.
    mirrored: BTreeMap<Entity, Sent<CameraId, Camera>>,
    /// The frame's cameras, kept between frames so that `Extract` does not allocate them.
    views: Vec<(Entity, Camera3d, LargeTransform)>,
}

impl ExtractState {
    pub(crate) fn new(
        ids: IdSpace,
        surface: SurfaceId,
        capture: Option<SurfaceId>,
        window: Option<WindowId>,
        size: (u32, u32),
    ) -> Self {
        Self {
            ids,
            surface,
            capture,
            window,
            size,
            minimized: false,
            occluded: false,
            generation: 0,
            meshes: BTreeMap::new(),
            cameras: BTreeMap::new(),
            mirrored: BTreeMap::new(),
            views: Vec::new(),
        }
    }

    /// A window may be minimized or covered before its first event.
    pub(crate) fn starts_as(&mut self, window: &WindowState) {
        if self.window == Some(window.id) {
            self.minimized = window.minimized;
            self.occluded = window.occluded;
        }
    }

    /// Follows the main window; returns a new size to configure.
    fn window_events<'e>(
        &mut self,
        events: impl Iterator<Item = &'e PlatformEvent>,
    ) -> Option<(u32, u32)> {
        let window = self.window?;
        let mut resized = None;
        for event in events {
            if event.window() != Some(window) {
                continue;
            }
            match *event {
                PlatformEvent::Resized { size, .. } => {
                    self.size = (size.width, size.height);
                    resized = Some(self.size);
                }
                PlatformEvent::Minimized { .. } => self.minimized = true,
                PlatformEvent::Restored { .. } => self.minimized = false,
                PlatformEvent::Occluded { occluded, .. } => self.occluded = occluded,
                _ => {}
            }
        }
        resized
    }

    /// Follows `window` on the null backend, which has none of its own.
    #[cfg(test)]
    pub(crate) fn follow(&mut self, window: WindowId) {
        self.window = Some(window);
    }

    fn visible(&self) -> bool {
        !self.minimized && !self.occluded && self.size.0 > 0 && self.size.1 > 0
    }
}

/// A `GlobalTransform` as the renderer's large-world transform; `None` for a degenerate one.
fn large(global: &GlobalTransform) -> Option<LargeTransform> {
    let (scale, rotation, translation) = global.affine().to_scale_rotation_translation()?;
    Some(LargeTransform::new(
        DVec3::new(
            f64::from(translation.x),
            f64::from(translation.y),
            f64::from(translation.z),
        ),
        rotation,
        scale,
    ))
}

fn color(color: DebugColor) -> LinearRgba {
    LinearRgba::new(color.r, color.g, color.b, color.a)
}

/// A shape of the engine's `DebugDraw` as the renderer's debug shape.
fn debug_shape(item: &DebugItem) -> Option<d3::DebugDraw> {
    let shape = match item.shape {
        DebugShape::Line { from, to } => d3::DebugShape::Line { from, to },
        DebugShape::Arrow { from, to } => d3::DebugShape::Arrow { from, to },
        DebugShape::Box {
            center,
            half_extents,
            rotation,
        } => d3::DebugShape::Box {
            center,
            half_extents,
            rotation,
        },
        DebugShape::Sphere { center, radius } => d3::DebugShape::Sphere { center, radius },
        DebugShape::Circle {
            center,
            normal,
            radius,
        } => d3::DebugShape::Circle {
            center,
            normal,
            radius,
        },
        DebugShape::Capsule {
            center,
            rotation,
            half_height,
            radius,
        } => d3::DebugShape::Capsule {
            center,
            rotation,
            half_height,
            radius,
        },
        DebugShape::Grid(grid) => d3::DebugShape::Grid(Grid {
            height: grid.height,
            cell: grid.cell,
            major_every: grid.major_every,
            color: color(grid.color),
            major_color: color(grid.major_color),
            fade_distance: grid.fade_distance,
        }),
        _ => return None,
    };
    Some(d3::DebugDraw {
        shape,
        color: color(item.color),
        depth_test: item.depth_test,
    })
}

/// The world's inputs of the extract.
type Inputs<'w, 's> = (Res<'w, FrameTime>, EventReader<'w, 's, PlatformEvent>);
/// The module's own state of the extract.
type Outputs<'w> = (
    ResMut<'w, ExtractState>,
    ResMut<'w, RenderFrame>,
    ResMut<'w, RenderStats>,
    ResMut<'w, ScreenCapture>,
    ResMut<'w, RenderPicks>,
);

/// The `Extract` system of the module.
pub(crate) fn extract(
    mut meshes: View<(Entity, &Mesh3d, &GlobalTransform)>,
    mut cameras: View<(Entity, &Camera3d, &GlobalTransform)>,
    (time, mut events): Inputs<'_, '_>,
    mut debug: ResMut<DebugDraw>,
    mut assets: ResMut<RenderAssets>,
    (mut state, mut frame, mut stats, mut capture, mut picks): Outputs<'_>,
) -> Result<(), EcsError> {
    let state = &mut *state;
    // The picks the renderer took last frame, then the answers of its report.
    picks.issued(std::mem::take(&mut frame.issued));
    let answers = frame
        .report
        .as_ref()
        .map(|r| r.picks.as_slice())
        .unwrap_or_default();
    picks.answer(
        answers.iter().map(|a| (a.request, a.object)),
        time.frame.get(),
    );
    if let Some(report) = frame.report.take() {
        stats.record(report);
    }
    if std::mem::take(&mut frame.recovered) {
        stats.recoveries = stats.recoveries.saturating_add(1);
    }
    if let Some(captured) = frame.captured.take() {
        capture.deliver(captured);
    }
    frame.capture = state.capture.is_some() && capture.take_request();

    let resize = state.window_events(events.read());
    if resize.is_some() {
        frame.resize = resize;
    }
    frame.visible = state.visible();
    frame.size = state.size;
    frame.input = Some(FrameInput::new(
        time.frame.get(),
        time.elapsed_secs(),
        time.delta_secs(),
    ));
    frame.real_delta = time.real_delta;
    if time.suspended || !frame.visible {
        // Nothing is drawn, for as long as the window stays so: the state of the world is not
        // recorded, or every frame would add to a list that nobody reads. `Sent` keeps what the
        // renderer knows, so the first frame drawn again sends the difference, once per object.
        // What the game recorded itself waits in `RenderAssets`, in order, and picks in
        // `RenderPicks` until they time out. Debug shapes live for one frame.
        debug.clear();
        return Ok(());
    }
    frame.picks = picks.take_queued();
    state.generation = state.generation.wrapping_add(1);
    let generation = state.generation;
    let mut commands = assets.take();

    // Mesh instances: new, changed, gone.
    for (entity, mesh, global) in meshes.iter()? {
        let Some(transform) = large(global) else {
            continue;
        };
        // The entity is the instance's object: picks and outlines name entities.
        let instance = MeshInstance {
            visible: mesh.visible,
            ..MeshInstance::new(mesh.mesh, mesh.material, transform).with_object(entity.to_bits())
        };
        match state.meshes.get_mut(&entity) {
            Some(sent) => {
                sent.seen = generation;
                if sent.value != instance {
                    if same_mesh(&sent.value, mesh.mesh, mesh.material, mesh.visible) {
                        commands.set_mesh_transform(sent.id, transform);
                    } else {
                        commands.update_mesh(sent.id, instance);
                    }
                    sent.value = instance;
                }
            }
            None => {
                let id = commands.spawn_mesh(instance);
                let sent = Sent {
                    id,
                    value: instance,
                    seen: generation,
                };
                state.meshes.insert(entity, sent);
            }
        }
    }
    state.meshes.retain(|_, sent| {
        let alive = sent.seen == generation;
        if !alive {
            commands.despawn_mesh(sent.id);
        }
        alive
    });

    // Cameras of the main window, and of its capture mirror.
    let mut views = std::mem::take(&mut state.views);
    views.clear();
    for (entity, camera, global) in cameras.iter()? {
        if let Some(transform) = large(global)
            && views.try_reserve(1).is_ok()
        {
            views.push((entity, *camera, transform));
        }
    }
    sync_cameras(
        &views,
        RenderTarget::Surface(state.surface),
        &mut state.cameras,
        generation,
        &mut commands,
    );
    if let Some(capture) = state.capture {
        sync_cameras(
            &views,
            RenderTarget::Surface(capture),
            &mut state.mirrored,
            generation,
            &mut commands,
        );
    }
    state.views = views;

    // The frame's debug shapes, then a clean list for the next frame.
    for item in debug.items() {
        if let Some(draw) = debug_shape(item) {
            commands.debug(draw);
        }
    }
    debug.clear();

    debug_assert!(commands.ids().same_space(&state.ids));
    *frame
        .commands
        .get_mut()
        .unwrap_or_else(PoisonError::into_inner) = Some(commands);
    Ok(())
}

/// Sends the cameras of one target: new, changed, gone.
fn sync_cameras(
    views: &[(Entity, Camera3d, LargeTransform)],
    target: RenderTarget,
    sent: &mut BTreeMap<Entity, Sent<CameraId, Camera>>,
    generation: u64,
    commands: &mut SceneCommands,
) {
    for &(entity, camera, transform) in views {
        let value = Camera {
            position: transform.translation,
            rotation: transform.rotation,
            projection: camera.projection,
            viewport: camera.viewport,
            exposure: camera.exposure,
            background: camera.background,
            order: camera.order,
            active: camera.active,
            ..Camera::new(target)
        };
        match sent.get_mut(&entity) {
            Some(sent) => {
                sent.seen = generation;
                if sent.value != value {
                    commands.update_camera(sent.id, value);
                    sent.value = value;
                }
            }
            None => {
                let id = commands.spawn_camera(value);
                let entry = Sent {
                    id,
                    value,
                    seen: generation,
                };
                sent.insert(entity, entry);
            }
        }
    }
    sent.retain(|_, sent| {
        let alive = sent.seen == generation;
        if !alive {
            commands.despawn_camera(sent.id);
        }
        alive
    });
}

fn same_mesh(sent: &MeshInstance, mesh: MeshId, material: MaterialId, visible: bool) -> bool {
    sent.mesh == mesh && sent.material == material && sent.visible == visible
}
