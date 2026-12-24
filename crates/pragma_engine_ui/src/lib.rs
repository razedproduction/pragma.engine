//! The UI integration module of the pragma engine (DECISIONS.md #2, #20, #21).
//!
//! [`UiModule`] (`"pragma.ui"`) puts pragma_ui's immediate facade into the runtime's frame:
//!
//! - in `PreUpdate` its system turns the frame's platform events (`FrameInput::events`, read as
//!   `EventReader<PlatformEvent>`) into the UI's input events: the pointer in **logical** pixels
//!   of the main window (physical pixels divided by the window's scale factor), buttons, the
//!   wheel, keys with their modifiers, text and the window's focus; it follows the window's size
//!   and scale factor (`Resized`, `ScaleFactorChanged`), so a resize or a DPI change lays the UI
//!   out again in the same frame;
//! - at the end of `PreUpdate` its exclusive step runs **one UI frame** on the engine's pool:
//!   the [`UiPanels`] — closures of the game's modules with `&mut World` — build the immediate
//!   UI, and [`UiCapture`] says which input the UI took, so the game's `Update` systems leave
//!   it alone (a click on a button does not also turn the camera);
//! - the frame's `UiOutput` goes through pragma_ui_renderer's [`UiBridge`] into the renderer's
//!   commands: texture pages created and updated by dirty rectangles, the mesh as one UI layer,
//!   sent only when it changed. Where the commands go is a [`UiSink`] the assembly gives
//!   ([`UiModule::with_sink`]), so this module does not depend on the renderer module (they are
//!   siblings, DECISIONS.md #2).
//!
//! ```
//! use pragma_engine_ui::{Anchor, OverlayWidgets, UiCapture, UiModule, UiPanels, UiStats};
//! use pragma_engine_ui::pragma_ui::prelude::ImWidgets;
//! use pragma_engine_core::pragma_runtime::prelude::*;
//!
//! let mut app = App::builder(AppConfig::default().with_workers(1))?
//!     .module(UiModule::new())?
//!     .build()?;
//! app.world_mut()
//!     .resource_mut::<UiPanels>()
//!     .ok_or("no panels")?
//!     .add("hello", |im: &mut pragma_engine_ui::pragma_ui::prelude::Im<'_>, _world: &mut World| {
//!         im.overlay(|im| {
//!             im.floating("Hello", Anchor::TopLeft(8.0, 8.0), |im| {
//!                 im.label("Привет, pragma");
//!             });
//!         });
//!     });
//! app.run(HeadlessRunner::frames(2))?;
//! let stats = app.world().resource::<UiStats>().ok_or("no stats")?;
//! assert_eq!(stats.frames, 2);
//! assert!(stats.nodes > 3);
//! assert_eq!(app.world().resource::<UiCapture>().map(|c| *c), Some(UiCapture::default()));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Without a window (tests, tools) the UI lays out for [`UiModule::with_viewport`]'s size.
#![forbid(unsafe_code)]

mod error;
mod input;
mod widgets;

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use pragma_engine_core::pragma_ecs::{EcsError, EventReader, Res, ResMut, World};
use pragma_engine_core::pragma_platform::PlatformEvent;
use pragma_engine_core::pragma_runtime::prelude::{
    BuildCx, Dependency, FrameTime, Module, Phase, RuntimeError, StartCx, StopCx, ThreadPool,
};
use pragma_engine_core::{WindowState, register_platform_events};
use pragma_ui::core::geometry::Size;
use pragma_ui::core::input::InputEvent;
use pragma_ui::core::texture::ExternalTexture;
use pragma_ui::prelude::{Im, Ui, UiInput, UiSettings};
use pragma_ui_renderer::pragma_renderer::core::{RenderTarget, SceneCommands};
use pragma_ui_renderer::pragma_renderer::d2::UiTexture;

pub use error::UiModuleError;
pub use pragma_ui;
pub use pragma_ui_renderer;
pub use pragma_ui_renderer::UiBridge;
pub use widgets::{Anchor, OverlayWidgets};

use input::Translator;

/// The module's name.
pub const NAME: &str = "pragma.ui";

/// The size the UI lays out for without a window, in physical pixels.
const HEADLESS_SIZE: (u32, u32) = (1280, 720);

/// Where the UI's layers go: the renderer's commands of this frame and the surfaces to draw on.
///
/// ```
/// use pragma_engine_ui::UiSink;
/// use pragma_engine_ui::pragma_ui_renderer::pragma_renderer::core::{IdSpace, RenderTarget, SceneCommands};
///
/// let ids = IdSpace::new();
/// let mut commands = SceneCommands::new(&ids);
/// let sink = UiSink::new(&mut commands, RenderTarget::Surface(ids.reserve()));
/// assert!(sink.mirror().is_none());
/// ```
#[derive(Debug)]
pub struct UiSink<'a> {
    commands: &'a mut SceneCommands,
    target: RenderTarget,
    mirror: Option<RenderTarget>,
}

impl<'a> UiSink<'a> {
    /// The UI drawn on `target` through `commands`.
    pub fn new(commands: &'a mut SceneCommands, target: RenderTarget) -> Self {
        Self {
            commands,
            target,
            mirror: None,
        }
    }

    /// The same layer drawn on a second target too (the renderer's capture mirror).
    #[must_use]
    pub fn with_mirror(mut self, mirror: Option<RenderTarget>) -> Self {
        self.mirror = mirror;
        self
    }

    /// The second target, if any.
    #[must_use]
    pub fn mirror(&self) -> Option<RenderTarget> {
        self.mirror
    }
}

/// Finds this frame's [`UiSink`] in the world (the assembly reads the renderer's resources);
/// `None` draws nothing this frame.
pub type SinkFn = for<'w> fn(&'w mut World) -> Option<UiSink<'w>>;

/// A part of the immediate UI: called once per frame inside the UI frame, with the world.
///
/// Implemented for every `FnMut(&mut Im<'_>, &mut World) + Send + 'static`.
pub trait UiPanel: Send + 'static {
    /// Builds this frame's widgets; reads and changes the world (resources, events, requests).
    fn show(&mut self, im: &mut Im<'_>, world: &mut World);
}

impl<F> UiPanel for F
where
    F: FnMut(&mut Im<'_>, &mut World) + Send + 'static,
{
    fn show(&mut self, im: &mut Im<'_>, world: &mut World) {
        self(im, world);
    }
}

/// The panels of the UI frame, in the order they were added: a world resource. Modules add
/// theirs at `build` or `start`.
#[derive(Default)]
pub struct UiPanels {
    // A `Mutex` makes the list `Sync` (a world resource); it is only reached through `&mut`,
    // so it is never locked.
    panels: Mutex<Vec<(&'static str, Box<dyn UiPanel>)>>,
}

impl fmt::Debug for UiPanels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut list = f.debug_list();
        if let Ok(panels) = self.panels.lock() {
            for (name, _) in panels.iter() {
                list.entry(name);
            }
        }
        list.finish()
    }
}

impl UiPanels {
    fn list(&mut self) -> &mut Vec<(&'static str, Box<dyn UiPanel>)> {
        self.panels
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a panel, drawn after the ones already there.
    pub fn add(&mut self, name: &'static str, panel: impl UiPanel) {
        let list = self.list();
        if list.try_reserve(1).is_ok() {
            list.push((name, Box::new(panel)));
        }
    }

    /// Removes the panels called `name`; whether there was one.
    pub fn remove(&mut self, name: &str) -> bool {
        let list = self.list();
        let before = list.len();
        list.retain(|(n, _)| *n != name);
        list.len() != before
    }

    /// The panels' names.
    #[must_use]
    pub fn names(&mut self) -> Vec<&'static str> {
        self.list().iter().map(|(name, _)| *name).collect()
    }
}

/// Which input the UI took this frame: a world resource, written at the end of `PreUpdate`.
/// Game systems of `Update` and later skip what it holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct UiCapture {
    /// The pointer is over UI that takes it (a widget, a floating window) or drags something
    /// the UI pressed: the game ignores pointer buttons, motion and the wheel.
    pub pointer: bool,
    /// A text field has the keyboard focus: the game ignores keys.
    pub keyboard: bool,
}

/// The renderer's textures behind the UI's external textures (viewport nodes, ui DECISIONS
/// #64): a world resource. A panel that shows a render texture maps its handle here; every
/// bridge of the UI module draws the handle with the mapped texture from this frame on.
///
/// ```
/// use pragma_engine_ui::UiExternals;
/// use pragma_engine_ui::pragma_ui::core::texture::ExternalTexture;
/// use pragma_engine_ui::pragma_ui_renderer::pragma_renderer::d2::UiTexture;
///
/// let mut externals = UiExternals::default();
/// externals.set(ExternalTexture(7), Some(UiTexture::White));
/// assert_eq!(externals.get(ExternalTexture(7)), Some(UiTexture::White));
/// externals.set(ExternalTexture(7), None);
/// assert_eq!(externals.get(ExternalTexture(7)), None);
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UiExternals {
    // `None` entries stay so that the bridges unmap the handle.
    map: Vec<(ExternalTexture, Option<UiTexture>)>,
}

impl UiExternals {
    /// Maps `handle` to `texture`, or unmaps it (`None`).
    pub fn set(&mut self, handle: ExternalTexture, texture: Option<UiTexture>) {
        match self.map.iter_mut().find(|(h, _)| *h == handle) {
            Some(entry) => entry.1 = texture,
            None => {
                if self.map.try_reserve(1).is_ok() {
                    self.map.push((handle, texture));
                }
            }
        }
    }

    /// The texture `handle` is mapped to.
    #[must_use]
    pub fn get(&self, handle: ExternalTexture) -> Option<UiTexture> {
        self.map
            .iter()
            .find(|(h, _)| *h == handle)
            .and_then(|(_, t)| *t)
    }

    fn apply(&self, bridge: &mut UiBridge) {
        for &(handle, texture) in &self.map {
            bridge.set_external(handle, texture);
        }
    }
}

/// The input of the current UI frame, for panels that route it themselves (the editor's
/// shortcuts and viewport tools): a world resource, replaced at the start of every UI frame.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct UiFrameInput {
    /// The frame's UI events (logical pixels of the main window).
    pub events: Vec<InputEvent>,
    /// The frame's real time step in seconds.
    pub dt: f32,
}

/// What the UI did: a world resource, updated every UI frame.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct UiStats {
    /// UI frames run.
    pub frames: u64,
    /// Frames whose layer went to the renderer (an unchanged mesh is not sent).
    pub frames_sent: u64,
    /// Texture pages created in the renderer.
    pub pages_created: u64,
    /// Partial texture page updates.
    pub pages_updated: u64,
    /// Bytes of texels uploaded.
    pub bytes_uploaded: u64,
    /// Warnings of the UI's reports.
    pub warnings: u64,
    /// Nodes in the UI's tree after the last frame.
    pub nodes: u32,
    /// Batches of the last frame's mesh.
    pub batches: u32,
    /// The viewport of the last frame in logical pixels.
    pub viewport: (f32, f32),
    /// The scale factor of the last frame.
    pub scale_factor: f32,
    /// The size the last frame was laid out for, in physical pixels.
    pub layout_size: (u32, u32),
    /// The content hash of the last frame's mesh.
    pub mesh_hash: u64,
}

/// The input of the next UI frame: a world resource of the module.
#[derive(Debug)]
struct UiInputState {
    translator: Translator,
    events: Vec<InputEvent>,
    time: f64,
    dt: f32,
}

/// The UI and its bridges, owned by the module's exclusive step.
struct Driver {
    ui: Ui,
    bridges: Vec<(RenderTarget, UiBridge)>,
}

impl fmt::Debug for Driver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Driver")
            .field("frame", &self.ui.frame_number())
            .field("bridges", &self.bridges.len())
            .finish_non_exhaustive()
    }
}

type Slot = Arc<Mutex<Option<Driver>>>;

/// The UI integration module. See the [crate docs](crate).
#[derive(Debug)]
pub struct UiModule {
    settings: UiSettings,
    sink: Option<SinkFn>,
    viewport: (u32, u32),
    driver: Slot,
}

impl Default for UiModule {
    fn default() -> Self {
        Self::new()
    }
}

impl UiModule {
    /// The module with the UI's default settings (the bundled font, the dark theme), drawing
    /// nothing until it has a [sink](Self::with_sink).
    #[must_use]
    pub fn new() -> Self {
        Self {
            settings: UiSettings::default(),
            sink: None,
            viewport: HEADLESS_SIZE,
            driver: Arc::new(Mutex::new(None)),
        }
    }

    /// With the UI's settings.
    #[must_use]
    pub fn with_settings(mut self, settings: UiSettings) -> Self {
        self.settings = settings;
        self
    }

    /// With the function that finds where the UI's layers go each frame.
    #[must_use]
    pub fn with_sink(mut self, sink: SinkFn) -> Self {
        self.sink = Some(sink);
        self
    }

    /// The size in physical pixels the UI lays out for when there is no window
    /// (`WindowState`).
    #[must_use]
    pub fn with_viewport(mut self, width: u32, height: u32) -> Self {
        self.viewport = (width, height);
        self
    }
}

impl Module for UiModule {
    fn name(&self) -> &'static str {
        NAME
    }

    fn dependencies(&self) -> &[Dependency] {
        // The platform module keeps the window's state and sends the events; the renderer's
        // resources are where the sink writes, so it starts before and stops after this module.
        const DEPENDENCIES: &[Dependency] = &[
            Dependency::optional("pragma.platform"),
            Dependency::optional("pragma.input"),
            Dependency::optional("pragma.render"),
        ];
        DEPENDENCIES
    }

    fn build(&mut self, cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        let world = cx.world();
        register_platform_events(world);
        world.insert_resource(UiPanels::default());
        world.insert_resource(UiCapture::default());
        world.insert_resource(UiStats::default());
        world.insert_resource(UiExternals::default());
        world.insert_resource(UiFrameInput::default());
        cx.add_system(Phase::PreUpdate, "input", collect_input)?;
        let driver = Arc::clone(&self.driver);
        let sink = self.sink;
        cx.add_exclusive_step(
            Phase::PreUpdate,
            "frame",
            move |world: &mut World, pool: &ThreadPool| frame(&driver, sink, world, pool),
        )?;
        Ok(())
    }

    fn start(&mut self, cx: &mut StartCx<'_>) -> Result<(), RuntimeError> {
        let ui = Ui::new(self.settings.clone()).map_err(UiModuleError::from)?;
        let world = cx.world();
        let translator = match world.resource::<WindowState>() {
            Some(state) => Translator::new(
                Some(state.id),
                (state.size.width, state.size.height),
                state.scale_factor,
            ),
            None => Translator::new(None, self.viewport, 1.0),
        };
        world.insert_resource(UiInputState {
            translator,
            events: Vec::new(),
            time: 0.0,
            dt: 0.0,
        });
        *self.driver.lock().unwrap_or_else(PoisonError::into_inner) = Some(Driver {
            ui,
            bridges: Vec::new(),
        });
        Ok(())
    }

    fn stop(&mut self, cx: &mut StopCx<'_>) -> Result<(), RuntimeError> {
        let driver = self
            .driver
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let world = cx.world();
        drop(world.remove_resource::<UiInputState>());
        // The renderer is still running: the layers and the pages are freed.
        if let (Some(mut driver), Some(sink)) = (driver, self.sink)
            && let Some(sink) = sink(world)
        {
            for (_, bridge) in &mut driver.bridges {
                bridge.release(sink.commands);
            }
        }
        Ok(())
    }
}

/// `PreUpdate`: the frame's platform events as UI events; the UI's clock on real time (it runs
/// while the simulation is paused).
fn collect_input(
    mut events: EventReader<PlatformEvent>,
    time: Res<FrameTime>,
    mut state: ResMut<UiInputState>,
) -> Result<(), EcsError> {
    let state = &mut *state;
    // The events of frames without a UI frame are still there: a key let go in the frame that
    // minimized the window is let go for the UI too.
    for event in events.read() {
        state.translator.translate(event, &mut state.events);
    }
    let dt = time.real_delta.as_secs_f64();
    state.dt = dt as f32;
    state.time += dt;
    Ok(())
}

/// The end of `PreUpdate`: one UI frame with the panels, its capture and stats, its output to
/// the renderer.
fn frame(
    driver: &Slot,
    sink: Option<SinkFn>,
    world: &mut World,
    pool: &ThreadPool,
) -> Result<(), RuntimeError> {
    let mut slot = driver.lock().unwrap_or_else(PoisonError::into_inner);
    let driver = slot.as_mut().ok_or(UiModuleError::NotStarted)?;
    let Some(mut input) = world.remove_resource::<UiInputState>() else {
        return Err(UiModuleError::NotStarted.into());
    };
    let (width, height) = input.translator.size;
    let suspended = world.resource::<FrameTime>().is_some_and(|t| t.suspended);
    let hidden = world
        .resource::<WindowState>()
        .is_some_and(|w| !w.is_visible());
    if width == 0 || height == 0 || suspended || hidden {
        // Minimized or covered: the renderer does not draw either, and frames for it would only
        // pile up. The whole UI frame is left out, not just its output: the output holds what
        // changed since the frame before, so none may be lost between two that are sent.
        world.insert_resource(input);
        return Ok(());
    }
    let scale = input.translator.scale_factor;
    let viewport = Size::new(
        (f64::from(width) / scale) as f32,
        (f64::from(height) / scale) as f32,
    );
    let ui_input = UiInput::new(input.time, viewport)
        .with_dt(input.dt)
        .with_scale_factor(scale as f32)
        .with_events(&input.events);
    if let Some(frame) = world.resource_mut::<UiFrameInput>() {
        frame.events.clone_from(&input.events);
        frame.dt = input.dt;
    }
    let mut panels = world.remove_resource::<UiPanels>().unwrap_or_default();
    let result = driver.ui.frame_with(pool, &ui_input, |im| {
        for (_, panel) in panels.list().iter_mut() {
            panel.show(im, world);
        }
    });
    let (layout_size, scale_factor) = ((width, height), ui_input.scale_factor);
    input.events.clear();
    world.insert_resource(panels);
    world.insert_resource(input);
    let output = result.map_err(UiModuleError::from)?;

    let consumed = output.consumed;
    world.insert_resource(UiCapture {
        pointer: consumed.pointer,
        keyboard: consumed.keyboard,
    });
    let mut sent = (0_u64, 0_u64, 0_u64, 0_u64);
    let mut failure = None;
    let externals = world
        .resource::<UiExternals>()
        .map(|e| e.clone())
        .unwrap_or_default();
    if let Some(sink) = sink.and_then(|sink| sink(world)) {
        for target in [Some(sink.target), sink.mirror].into_iter().flatten() {
            let bridge = match driver.bridges.iter().position(|(t, _)| *t == target) {
                Some(i) => driver.bridges.get_mut(i).map(|(_, b)| b),
                None => {
                    driver.bridges.push((target, UiBridge::new(target)));
                    driver.bridges.last_mut().map(|(_, b)| b)
                }
            };
            let Some(bridge) = bridge else { continue };
            externals.apply(bridge);
            match bridge.update(sink.commands, &output, layout_size) {
                Ok(report) => {
                    sent.0 = sent.0.saturating_add(u64::from(report.frame_sent));
                    sent.1 = sent.1.saturating_add(u64::from(report.pages_created));
                    sent.2 = sent.2.saturating_add(u64::from(report.pages_updated));
                    sent.3 = sent.3.saturating_add(report.bytes_uploaded);
                }
                // The layer keeps its last frame; the next update tries again.
                Err(error) => failure = Some(error),
            }
        }
    }
    let counters = *output.report.counters();
    let warnings = u64::try_from(output.report.warnings().len()).unwrap_or(u64::MAX);
    let mesh_hash = output.mesh_hash();
    if let Some(stats) = world.resource_mut::<UiStats>() {
        stats.frames = stats.frames.saturating_add(1);
        stats.frames_sent = stats.frames_sent.saturating_add(sent.0);
        stats.pages_created = stats.pages_created.saturating_add(sent.1);
        stats.pages_updated = stats.pages_updated.saturating_add(sent.2);
        stats.bytes_uploaded = stats.bytes_uploaded.saturating_add(sent.3);
        stats.warnings = stats.warnings.saturating_add(warnings);
        stats.nodes = counters.nodes;
        stats.batches = counters.batches;
        stats.viewport = (viewport.width, viewport.height);
        stats.scale_factor = scale_factor;
        stats.layout_size = layout_size;
        stats.mesh_hash = mesh_hash;
    }
    match failure {
        Some(error) => Err(UiModuleError::from(error).into()),
        None => Ok(()),
    }
}
