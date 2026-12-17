//! The editor in the pragma engine (DECISIONS.md #24, #25).
//!
//! pragma.component-editor's library is the editor's model, panels and tools; it leaves the
//! picture to the engine through a narrow **viewport contract** (`ViewportHost`, editor
//! DECISIONS #9). This crate is the engine's side of it:
//!
//! - [`RenderHost`] implements `ViewportHost` over the renderer: each viewport is a **render
//!   texture** of the viewport's size in physical pixels with its own camera (object ids on);
//!   the overlay's lines become the renderer's debug lines (over the scene or depth-tested), the
//!   selection becomes **outlines** (`SelectionOutline`, the primary entity in its own group),
//!   and picks go to the renderer's asynchronous pick (`RenderPicks`), answered a frame or two
//!   later by mapping the mesh object back to its live scene id;
//! - [`EditorUiModule`] (`"pragma.editor.ui"`) runs the editor's frame inside the UI frame, in
//!   the order the editor library asks for: `handle_input` (shortcuts, the viewport's tools) →
//!   `render_viewport` → the panels (`Editor::ui`), maps `Editor::VIEWPORT_TEXTURE` to the
//!   viewport's render texture for the UI's bridges, and sends the editor's play / pause / step
//!   as the runtime's control events of the next frame. The editor's requests apply in
//!   `PostUpdate` (`EditorModule`, the editor library's sync point);
//! - [`runner_input`], the runner's side of a play session (editor DECISIONS #17, #18): the
//!   runner calls it with each frame's filled `FrameInput` before `App::frame`
//!   (`PlatformRunner::with_input_filter`). It adds the editor's control events to the frame
//!   (a stop's pause reaches the frame right after the restore). While a session runs it
//!   records the frame
//!   (`Editor::record_input`); while the timeline replays it gives the app the recorded frame's
//!   time step and control events instead (`Editor::next_replay_input`), with the live platform
//!   events kept, so the editor's UI and the window stay live ([`RunnerInput`]).
//!
//! ```
//! use pragma_editor::{Editor, EditorModule, EditorResource};
//! use pragma_engine_core::pragma_runtime::prelude::*;
//! use pragma_engine_editor::{EditorUiModule, ViewportHosts};
//! use pragma_engine_renderer::{RenderBackend, RenderConfig, RenderModule};
//! use pragma_engine_ui::UiModule;
//!
//! let render = RenderConfig::new(RenderBackend::Null { width: 320, height: 200 });
//! let mut app = App::builder(AppConfig::default().with_workers(1))?
//!     .module(TransformModule::default())?
//!     .module(RenderModule::new(render))?
//!     .module(UiModule::new())?
//!     .module(EditorModule::new(Editor::new()))?
//!     .module(EditorUiModule::new())?
//!     .build()?;
//! app.start()?;
//! let mut input = FrameInput::new();
//! for frame in 1..=3_u64 {
//!     input.now = std::time::Duration::from_millis(frame * 16);
//!     app.frame(&mut input)?;
//!     input.clear();
//! }
//! // The panels laid out the scene view; the engine rendered it into a texture.
//! let views = app.world().resource::<ViewportHosts>().map(|h| h.views());
//! assert_eq!(views, Some(1));
//! app.stop()?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::Duration;

use pragma_editor::Editor;
use pragma_editor::EditorResource;
use pragma_editor::core::pragma_ecs::{Entity, World};
use pragma_editor::core::pragma_math::{DVec3, Vec3};
use pragma_editor::core::{
    CameraView, Overlay, OverlayColor, PickPoll, PickTicket, ViewportError, ViewportHost,
    ViewportId, ViewportSize, ViewportTexture,
};
use pragma_editor::core::{SceneId, resolve};
use pragma_engine_core::WindowRequests;
use pragma_engine_core::pragma_runtime::prelude::{
    BuildCx, Dependency, FrameInput, Module, RuntimeError, StartCx, StopCx,
};
use pragma_engine_renderer::pragma_renderer::core::{
    LinearRgba, ObjectId, RenderTarget, RenderTextureDesc, SceneCommands, TextureId,
};
use pragma_engine_renderer::pragma_renderer::d2::UiTexture;
use pragma_engine_renderer::pragma_renderer::d3::{
    self, Background, Camera, CameraId, DebugCommands, Outline, OutlineCommands, Projection,
    Scene3dCommands,
};
use pragma_engine_renderer::{PickState, RenderAssets, RenderPicks};
use pragma_engine_ui::{UiExternals, UiFrameInput, UiPanels};

pub use pragma_editor;

/// The module's name.
pub const NAME: &str = "pragma.editor.ui";

/// The `tracing` target of this crate's events.
pub const LOG_TARGET: &str = "pragma_engine_editor";

/// The outline group of the primary selected entity (drawn over the others).
const PRIMARY_GROUP: u8 = 0;
/// The outline group of the rest of the selection.
const SELECTION_GROUP: u8 = 1;
/// The primary entity's outline color (sRGB).
const PRIMARY_COLOR: [u8; 4] = [0xFF, 0x9A, 0x2E, 0xFF];
/// The other selected entities' outline color (sRGB).
const SELECTION_COLOR: [u8; 4] = [0xFF, 0xD2, 0x8C, 0xC0];
/// The outlines' width in physical pixels.
const OUTLINE_WIDTH: f32 = 2.5;

/// An sRGB color with alpha as the renderer's display-referred color.
fn color([r, g, b, a]: [u8; 4]) -> LinearRgba {
    LinearRgba::from_srgb8(r, g, b, a)
}

fn dvec3(v: Vec3) -> DVec3 {
    DVec3::new(f64::from(v.x), f64::from(v.y), f64::from(v.z))
}

/// One viewport as the renderer holds it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct View {
    texture: TextureId,
    camera: CameraId,
    size: ViewportSize,
    /// The camera last sent.
    sent: Camera,
}

/// The renderer's side of the editor's viewports: a world resource of [`EditorUiModule`].
///
/// ```
/// let hosts = pragma_engine_editor::ViewportHosts::default();
/// assert_eq!(hosts.views(), 0);
/// assert!(hosts.texture(pragma_engine_editor::pragma_editor::core::ViewportId::MAIN).is_none());
/// ```
#[derive(Debug, Default)]
pub struct ViewportHosts {
    views: BTreeMap<ViewportId, View>,
    /// The outlines last sent, as (primary, others).
    outlined: Option<(Vec<u64>, Vec<u64>)>,
    /// Frames rendered into viewports since the start.
    pub rendered: u64,
}

impl ViewportHosts {
    /// The viewports rendered so far.
    #[must_use]
    pub fn views(&self) -> usize {
        self.views.len()
    }

    /// The render texture of `viewport`, once it was rendered.
    #[must_use]
    pub fn texture(&self, viewport: ViewportId) -> Option<TextureId> {
        self.views.get(&viewport).map(|v| v.texture)
    }

    /// The size of `viewport`'s render texture in pixels.
    #[must_use]
    pub fn size(&self, viewport: ViewportId) -> Option<ViewportSize> {
        self.views.get(&viewport).map(|v| v.size)
    }

    /// Removes the renderer's textures and cameras (the module stops).
    pub fn release(&mut self, commands: &mut SceneCommands) {
        for view in std::mem::take(&mut self.views).into_values() {
            commands.despawn_camera(view.camera);
            commands.remove_texture(view.texture);
        }
        if self.outlined.take().is_some() {
            commands.clear_outline(PRIMARY_GROUP);
            commands.clear_outline(SELECTION_GROUP);
        }
    }
}

/// The viewport contract over the renderer for one frame: the hosts' state, the frame's scene
/// commands and the renderer's picks.
///
/// ```
/// use pragma_editor::core::{CameraView, Overlay, PickPoll, ViewportHost, ViewportId, ViewportSize};
/// use pragma_engine_editor::{RenderHost, ViewportHosts};
/// use pragma_engine_renderer::RenderPicks;
/// use pragma_engine_renderer::pragma_renderer::core::{IdSpace, SceneCommands};
///
/// let mut hosts = ViewportHosts::default();
/// let mut commands = SceneCommands::new(&IdSpace::new());
/// let mut picks = RenderPicks::default();
/// let world = pragma_editor::core::pragma_ecs::World::new();
/// let mut host = RenderHost::new(&world, &mut hosts, &mut commands, &mut picks);
/// let size = ViewportSize::new(320, 200);
/// let texture = host.render(ViewportId::MAIN, size, &CameraView::default(), &Overlay::default())?;
/// let ticket = host.request_pick(ViewportId::MAIN, 160, 100)?;
/// assert_eq!(host.poll_pick(ticket), PickPoll::Pending);
/// assert!(host.request_pick(ViewportId::MAIN, 320, 0).is_err());
/// use pragma_engine_renderer::pragma_renderer::core::ObjectId;
/// assert_eq!(hosts.texture(ViewportId::MAIN).map(|t| t.raw().to_bits()), Some(texture.0));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct RenderHost<'a> {
    world: &'a World,
    hosts: &'a mut ViewportHosts,
    commands: &'a mut SceneCommands,
    picks: &'a mut RenderPicks,
}

impl<'a> RenderHost<'a> {
    /// The host of this frame.
    pub fn new(
        world: &'a World,
        hosts: &'a mut ViewportHosts,
        commands: &'a mut SceneCommands,
        picks: &'a mut RenderPicks,
    ) -> Self {
        Self {
            world,
            hosts,
            commands,
            picks,
        }
    }

    /// The overlay's selection as outlines, sent when it changed.
    fn outlines(&mut self, selected: &[SceneId]) {
        let object = |id: &SceneId| resolve(self.world, *id).ok().map(Entity::to_bits);
        let mut ids = selected.iter();
        // The last one is the primary (the editor's overlay order).
        let primary: Vec<u64> = ids.next_back().and_then(object).into_iter().collect();
        let others: Vec<u64> = ids.filter_map(object).collect();
        let next = (primary, others);
        if self.hosts.outlined.as_ref() == Some(&next) {
            return;
        }
        let (primary, others) = &next;
        for (group, objects, rgba) in [
            (PRIMARY_GROUP, primary, PRIMARY_COLOR),
            (SELECTION_GROUP, others, SELECTION_COLOR),
        ] {
            if objects.is_empty() {
                self.commands.clear_outline(group);
            } else {
                let outline = Outline::new(objects.clone(), color(rgba)).with_width(OUTLINE_WIDTH);
                self.commands.set_outline(group, outline);
            }
        }
        self.hosts.outlined = Some(next);
    }
}

/// The renderer's camera of a viewport.
fn camera(target: RenderTarget, view: &CameraView) -> Camera {
    Camera {
        position: dvec3(view.position),
        rotation: view.rotation,
        // The renderer's perspective has an infinite far plane; x and y match the editor's.
        projection: Projection::Perspective {
            fov_y: view.fov_y,
            near: view.near,
        },
        background: Background::Sky,
        object_ids: true,
        ..Camera::new(target)
    }
}

impl ViewportHost for RenderHost<'_> {
    fn render(
        &mut self,
        viewport: ViewportId,
        size: ViewportSize,
        view: &CameraView,
        overlay: &Overlay,
    ) -> Result<ViewportTexture, ViewportError> {
        if size.is_empty() {
            return Err(ViewportError::ZeroSize);
        }
        let entry = match self.hosts.views.get_mut(&viewport) {
            Some(entry) => {
                if entry.size != size {
                    self.commands
                        .resize_render_texture(entry.texture, size.width, size.height);
                    tracing::debug!(
                        target: LOG_TARGET,
                        "viewport {} resized to {}×{}",
                        viewport.0,
                        size.width,
                        size.height
                    );
                    entry.size = size;
                }
                let next = camera(RenderTarget::Texture(entry.texture), view);
                if next != entry.sent {
                    self.commands.update_camera(entry.camera, next);
                    entry.sent = next;
                }
                *entry
            }
            None => {
                let texture = self
                    .commands
                    .add_render_texture(RenderTextureDesc::new(size.width, size.height));
                let sent = camera(RenderTarget::Texture(texture), view);
                let camera = self.commands.spawn_camera(sent);
                let entry = View {
                    texture,
                    camera,
                    size,
                    sent,
                };
                self.hosts.views.insert(viewport, entry);
                tracing::info!(
                    target: LOG_TARGET,
                    "viewport {}: a {}×{} render texture with its camera",
                    viewport.0,
                    size.width,
                    size.height
                );
                entry
            }
        };
        for line in &overlay.lines {
            let OverlayColor(rgba) = line.color;
            self.commands.debug(d3::DebugDraw {
                shape: d3::DebugShape::Line {
                    from: dvec3(line.a),
                    to: dvec3(line.b),
                },
                color: color(rgba),
                depth_test: !line.on_top,
            });
        }
        self.outlines(&overlay.selected);
        self.hosts.rendered = self.hosts.rendered.saturating_add(1);
        Ok(ViewportTexture(entry.texture.raw().to_bits()))
    }

    fn request_pick(
        &mut self,
        viewport: ViewportId,
        x: u32,
        y: u32,
    ) -> Result<PickTicket, ViewportError> {
        let view = self
            .hosts
            .views
            .get(&viewport)
            .ok_or(ViewportError::UnknownViewport(viewport))?;
        if x >= view.size.width || y >= view.size.height {
            return Err(ViewportError::OutOfBounds { x, y });
        }
        let ticket = self
            .picks
            .request(RenderTarget::Texture(view.texture), x, y);
        tracing::debug!(target: LOG_TARGET, "pick at ({x}, {y}) of viewport {}", viewport.0);
        Ok(PickTicket(ticket.0))
    }

    fn poll_pick(&mut self, ticket: PickTicket) -> PickPoll {
        match self
            .picks
            .poll(pragma_engine_renderer::PickTicket(ticket.0))
        {
            PickState::Pending => PickPoll::Pending,
            PickState::Ready(object) => {
                let answer = pick_answer(self.world, object.map(|o| o.get()));
                tracing::debug!(target: LOG_TARGET, "pick answered: {answer:?}");
                answer
            }
            _ => PickPoll::Lost,
        }
    }
}

/// The editor's frame inside the UI frame. See the [crate docs](crate).
#[derive(Debug, Default)]
pub struct EditorUiModule {
    _private: (),
}

impl EditorUiModule {
    /// The module.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Module for EditorUiModule {
    fn name(&self) -> &'static str {
        NAME
    }

    fn dependencies(&self) -> &[Dependency] {
        const DEPENDENCIES: &[Dependency] = &[
            Dependency::required(pragma_engine_renderer::NAME),
            Dependency::required(pragma_engine_ui::NAME),
            Dependency::required("editor"),
        ];
        DEPENDENCIES
    }

    fn build(&mut self, cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        let world = cx.world();
        world.insert_resource(ViewportHosts::default());
        world.insert_resource(RunnerInput::default());
        if !world.contains_resource::<WindowRequests>() {
            world.insert_resource(WindowRequests::default());
        }
        Ok(())
    }

    fn start(&mut self, cx: &mut StartCx<'_>) -> Result<(), RuntimeError> {
        let world = cx.world();
        let panels = world
            .resource_mut::<UiPanels>()
            .ok_or_else(|| RuntimeError::from(MissingResource("UiPanels")))?;
        panels.add("editor", editor_frame);
        tracing::info!(target: LOG_TARGET, "the editor joined the UI frame");
        Ok(())
    }

    fn stop(&mut self, cx: &mut StopCx<'_>) -> Result<(), RuntimeError> {
        let world = cx.world();
        if let Some(panels) = world.resource_mut::<UiPanels>() {
            panels.remove("editor");
        }
        world.remove_resource::<RunnerInput>();
        let hosts = world.remove_resource::<ViewportHosts>();
        if let (Some(mut hosts), Some(assets)) = (hosts, world.resource_mut::<RenderAssets>()) {
            hosts.release(assets.commands());
        }
        Ok(())
    }
}

/// A resource the module needs is missing (a module it depends on did not insert it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissingResource(pub &'static str);

impl std::fmt::Display for MissingResource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the resource {} is missing", self.0)
    }
}

impl std::error::Error for MissingResource {}

impl From<MissingResource> for RuntimeError {
    fn from(error: MissingResource) -> Self {
        RuntimeError::custom(error)
    }
}

/// The resources the editor's frame borrows from the world while the world is read.
struct Borrowed {
    editor: EditorResource,
    hosts: ViewportHosts,
    assets: RenderAssets,
    picks: RenderPicks,
}

impl Borrowed {
    fn take(world: &mut World) -> Option<Self> {
        let editor = world.remove_resource::<EditorResource>();
        let hosts = world.remove_resource::<ViewportHosts>();
        let assets = world.remove_resource::<RenderAssets>();
        let picks = world.remove_resource::<RenderPicks>();
        match (editor, hosts, assets, picks) {
            (Some(editor), Some(hosts), Some(assets), Some(picks)) => Some(Self {
                editor,
                hosts,
                assets,
                picks,
            }),
            (editor, hosts, assets, picks) => {
                // Put back what was there: the editor waits for the rest.
                if let Some(r) = editor {
                    world.insert_resource(r);
                }
                if let Some(r) = hosts {
                    world.insert_resource(r);
                }
                if let Some(r) = assets {
                    world.insert_resource(r);
                }
                if let Some(r) = picks {
                    world.insert_resource(r);
                }
                None
            }
        }
    }

    fn put_back(self, world: &mut World) {
        world.insert_resource(self.editor);
        world.insert_resource(self.hosts);
        world.insert_resource(self.assets);
        world.insert_resource(self.picks);
    }
}

/// The editor's UI panel: input, viewport, panels, control events.
fn editor_frame(im: &mut pragma_engine_ui::pragma_ui::prelude::Im<'_>, world: &mut World) {
    let Some(mut b) = Borrowed::take(world) else {
        return;
    };
    let input = world
        .resource::<UiFrameInput>()
        .map(|i| i.clone())
        .unwrap_or_default();
    let editor: &mut Editor = &mut b.editor.0;
    {
        let mut host = RenderHost::new(world, &mut b.hosts, b.assets.commands(), &mut b.picks);
        editor.handle_input(&input.events, im.ui(), world, &mut host, input.dt);
        if let Err(error) = editor.render_viewport(&mut host, world) {
            tracing::warn!(target: LOG_TARGET, "viewport: {error}");
        }
    }
    let texture = b.hosts.texture(ViewportId::MAIN).map(UiTexture::Asset);
    if let Some(externals) = world.resource_mut::<UiExternals>() {
        externals.set(Editor::VIEWPORT_TEXTURE, texture);
    }
    editor.ui(im, world);
    let control = editor.take_control_events();
    if !control.is_empty()
        && let Some(requests) = world.resource_mut::<WindowRequests>()
    {
        for event in control {
            tracing::debug!(target: LOG_TARGET, "control event {event:?}");
            requests.control(event);
        }
    }
    b.put_back(world);
}

/// What [`runner_input`] keeps between frames: a world resource of [`EditorUiModule`].
///
/// A replayed frame keeps the live frame's platform events (the editor's UI, the window, a
/// close request) and gets the recording's control events after the live ones. Its time step is
/// the recorded one (the difference of the recorded `now` of this frame and of the frame
/// replayed before it, in the same pass from the start), added to the `now` last given to the
/// app, so the clock stays monotonic and the simulation takes the recorded number of fixed
/// steps. The first frame of a pass has no recorded predecessor: it takes the live frame's step.
///
/// ```
/// let input = pragma_engine_editor::RunnerInput::default();
/// assert_eq!(input.replayed(), 0);
/// ```
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RunnerInput {
    /// The `now` last given to the app.
    given: Duration,
    /// The replay's resets and cursor after the last replayed frame, and its recorded `now`.
    last: Option<(u64, usize, Duration)>,
    /// Frames replayed since the start.
    replayed: u64,
}

impl RunnerInput {
    /// The frames the app was given from a replay since the start.
    #[must_use]
    pub fn replayed(&self) -> u64 {
        self.replayed
    }

    fn frame(&mut self, editor: &mut Editor, input: &mut FrameInput) {
        // The control events the editor's requests made in the last frame's `PostUpdate` (play,
        // pause, the pause of a stop): this frame's, not the next one's through the UI.
        input.control.extend(editor.take_control_events());
        // An empty input allocates nothing; only a recorded frame with control events does.
        let mut replayed = FrameInput::new();
        if editor.next_replay_input(&mut replayed) {
            let at = editor.replay().map(|r| (r.resets(), r.cursor()));
            let recorded = replayed.now;
            let step = match (self.last, at) {
                (Some((resets, cursor, before)), Some((r, c)))
                    if resets == r && cursor.checked_add(1) == Some(c) =>
                {
                    recorded.saturating_sub(before)
                }
                _ => input.now.saturating_sub(self.given),
            };
            self.last = at.map(|(r, c)| (r, c, recorded));
            input.now = self.given.saturating_add(step);
            input.control.append(&mut replayed.control);
            self.replayed = self.replayed.saturating_add(1);
        } else {
            editor.record_input(input);
        }
        self.given = self.given.max(input.now);
    }
}

/// The editor's part of the runner's frame (see [`RunnerInput`]): call it with the frame's
/// filled input right before `App::frame`, as `PlatformRunner::with_input_filter` does. Without
/// the editor or [`EditorUiModule`] in the world it leaves the input alone.
///
/// ```
/// use pragma_editor::{Editor, EditorModule, EditorResource};
/// use pragma_editor::core::EditorRequest;
/// use pragma_engine_core::pragma_runtime::prelude::*;
/// use pragma_engine_editor::{EditorUiModule, RunnerInput, runner_input};
/// use pragma_engine_renderer::{RenderBackend, RenderConfig, RenderModule};
/// use pragma_engine_ui::UiModule;
///
/// let render = RenderConfig::new(RenderBackend::Null { width: 320, height: 200 });
/// let mut app = App::builder(AppConfig::default().with_workers(1))?
///     .module(TransformModule::default())?
///     .module(RenderModule::new(render))?
///     .module(UiModule::new())?
///     .module(EditorModule::new(Editor::new()))?
///     .module(EditorUiModule::new())?
///     .build()?;
/// app.start()?;
/// let mut frame = |app: &mut App, n: u64| -> Result<(), RuntimeError> {
///     let mut input = FrameInput::at(std::time::Duration::from_millis(n * 16));
///     runner_input(app.world_mut(), &mut input);
///     app.frame(&mut input)
/// };
/// let request = |app: &mut App, r: EditorRequest| {
///     if let Some(e) = app.world_mut().resource_mut::<EditorResource>() {
///         e.0.request(r);
///     }
/// };
/// // Play and stop: the frames from the one after Play to the one Stop applies in are recorded.
/// request(&mut app, EditorRequest::Play);
/// for n in 1..=5 {
///     frame(&mut app, n)?;
/// }
/// request(&mut app, EditorRequest::Stop);
/// frame(&mut app, 6)?;
/// let len = app.world().resource::<EditorResource>().and_then(|e| e.0.replay().map(|r| r.len()));
/// assert_eq!(len, Some(5));
/// // The timeline replays them: the app is given the recorded frames.
/// request(&mut app, EditorRequest::TimelineSeek(5));
/// for n in 7..=12 {
///     frame(&mut app, n)?;
/// }
/// let replayed = app.world().resource::<RunnerInput>().map(|r| r.replayed());
/// assert_eq!(replayed, Some(5));
/// app.stop()?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn runner_input(world: &mut World, input: &mut FrameInput) {
    let Some(state) = world.resource_mut::<RunnerInput>() else {
        return;
    };
    let mut state = *state;
    if let Some(editor) = world.resource_mut::<EditorResource>() {
        state.frame(&mut editor.0, input);
    }
    if let Some(slot) = world.resource_mut::<RunnerInput>() {
        *slot = state;
    }
}

// A stale hit must not clear a newer selection like a background click would.
fn pick_answer(world: &World, object: Option<u64>) -> PickPoll {
    let Some(bits) = object else {
        return PickPoll::Ready(None);
    };
    let entity = Entity::from_bits(bits);
    match world.get::<SceneId>(entity).copied() {
        Some(id) if resolve(world, id).ok() == Some(entity) => PickPoll::Ready(Some(id)),
        _ => PickPoll::Lost,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pragma_editor::core::pragma_runtime::scene::assign_scene_ids;

    #[test]
    fn delayed_hit_does_not_follow_a_reused_scene_id() -> Result<(), Box<dyn std::error::Error>> {
        let mut world = World::new();
        let id = SceneId(97);
        let old = world.spawn_bundle((id,))?;
        assign_scene_ids(&mut world)?;
        let hit = Some(old.to_bits());
        assert_eq!(pick_answer(&world, hit), PickPoll::Ready(Some(id)));
        world.despawn(old)?;
        let new = world.spawn_bundle((id,))?;
        assign_scene_ids(&mut world)?;
        assert_eq!(pick_answer(&world, hit), PickPoll::Lost);
        assert_eq!(pick_answer(&world, None), PickPoll::Ready(None));
        assert_eq!(
            pick_answer(&world, Some(new.to_bits())),
            PickPoll::Ready(Some(id))
        );
        Ok(())
    }
}
