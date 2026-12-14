//! The main window as the integration modules see it: shared types written by
//! pragma_engine_platform and read by the input and renderer modules, so the modules stay
//! siblings (DECISIONS.md #2, #9).

use pragma_ecs::{Events, World};
use pragma_platform::{CursorGrab, PhysicalSize, PlatformEvent, WindowHandles, WindowId};
use pragma_runtime::prelude::ControlEvent;

/// The app's main window: a world resource the platform runner inserts before the app is built,
/// so a module can create what needs the OS window at `start` (the renderer's surface).
///
/// The handles keep the OS window reachable; the window itself is owned by the platform, which
/// outlives the app (the runner borrows it).
#[derive(Debug, Clone)]
pub struct MainWindow {
    /// The platform's id of the window.
    pub id: WindowId,
    /// The raw handles of the window, for GPU surfaces.
    pub handles: WindowHandles,
    /// The client area in physical pixels when the app started.
    pub size: PhysicalSize,
}

/// The state of the main window, kept current by the platform module from the frame's platform
/// events: a world resource.
///
/// ```
/// use pragma_engine_core::WindowState;
/// use pragma_engine_core::pragma_platform::{PhysicalSize, WindowId};
///
/// let state = WindowState::new(WindowId::from_raw(1), PhysicalSize::new(800, 600), 1.0);
/// assert!(state.is_visible());
/// assert_eq!(state.aspect(), 800.0 / 600.0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowState {
    /// The window.
    pub id: WindowId,
    /// The client area in physical pixels.
    pub size: PhysicalSize,
    /// Physical pixels per logical pixel.
    pub scale_factor: f64,
    /// Whether it has the keyboard focus.
    pub focused: bool,
    /// Whether it is minimized.
    pub minimized: bool,
    /// Whether it is fully hidden by other windows, where the OS reports it.
    pub occluded: bool,
}

impl WindowState {
    /// A focused, visible window of `size`.
    #[must_use]
    pub fn new(id: WindowId, size: PhysicalSize, scale_factor: f64) -> Self {
        Self {
            id,
            size,
            scale_factor,
            focused: true,
            minimized: false,
            occluded: false,
        }
    }

    /// Whether anything rendered to it can be seen: not minimized, not occluded, not empty.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        !self.minimized && !self.occluded && !self.size.is_empty()
    }

    /// Width over height; 1 for an empty size.
    #[must_use]
    pub fn aspect(&self) -> f32 {
        if self.size.height == 0 {
            1.0
        } else {
            self.size.width as f32 / self.size.height as f32
        }
    }

    /// Applies a window event of this window; returns whether it changed the state.
    ///
    /// ```
    /// use pragma_engine_core::WindowState;
    /// use pragma_engine_core::pragma_platform::{PhysicalSize, PlatformEvent, WindowId};
    ///
    /// let window = WindowId::from_raw(1);
    /// let mut state = WindowState::new(window, PhysicalSize::new(800, 600), 1.0);
    /// assert!(state.apply(&PlatformEvent::Minimized { window }));
    /// assert!(!state.is_visible());
    /// ```
    pub fn apply(&mut self, event: &PlatformEvent) -> bool {
        if event.window() != Some(self.id) {
            return false;
        }
        let before = *self;
        match *event {
            PlatformEvent::Resized { size, .. } => self.size = size,
            PlatformEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale_factor = scale_factor;
            }
            PlatformEvent::Focused { focused, .. } => self.focused = focused,
            PlatformEvent::Minimized { .. } => self.minimized = true,
            PlatformEvent::Restored { .. } => self.minimized = false,
            PlatformEvent::Occluded { occluded, .. } => self.occluded = occluded,
            _ => {}
        }
        *self != before
    }
}

/// Makes sure the world can hold the platform's events: the runner sends the frame's
/// [`PlatformEvent`]s through the runtime's `FrameInput::events`, and systems read them with an
/// `EventReader<PlatformEvent>` in every phase of that frame. Every module that reads them calls
/// this at `build`, so it works with or without the platform module (tests, tools).
///
/// ```
/// use pragma_engine_core::register_platform_events;
/// use pragma_engine_core::pragma_ecs::{Events, World};
/// use pragma_engine_core::pragma_platform::PlatformEvent;
///
/// let mut world = World::new();
/// register_platform_events(&mut world);
/// assert!(world.contains_resource::<Events<PlatformEvent>>());
/// ```
pub fn register_platform_events(world: &mut World) {
    if !world.contains_resource::<Events<PlatformEvent>>() {
        world.insert_resource(Events::<PlatformEvent>::new());
    }
}

/// What the frame asks of the window and of the loop, applied by the platform runner after the
/// frame: a world resource any system writes.
///
/// Control events (pause, time scale, exit) enter the **next** frame through the runtime's
/// `FrameInput`, so a recorded session replays them (runtime DECISIONS #28).
///
/// ```
/// use pragma_engine_core::WindowRequests;
/// use pragma_engine_core::pragma_platform::CursorGrab;
/// use pragma_engine_core::pragma_runtime::prelude::ControlEvent;
///
/// let mut requests = WindowRequests::default();
/// requests.grab_cursor(CursorGrab::Locked);
/// requests.control(ControlEvent::SetPaused(true));
/// assert_eq!(requests.take_cursor_grab(), Some(CursorGrab::Locked));
/// assert_eq!(requests.take_cursor_grab(), None);
/// assert_eq!(requests.drain_control().count(), 1);
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowRequests {
    cursor_grab: Option<CursorGrab>,
    control: Vec<ControlEvent>,
    dropped: u64,
}

impl WindowRequests {
    /// Asks to grab the cursor (`Locked` hides it for a fly camera) or release it (`None`).
    pub fn grab_cursor(&mut self, grab: CursorGrab) {
        self.cursor_grab = Some(grab);
    }

    /// The cursor request of the frame, once.
    pub fn take_cursor_grab(&mut self) -> Option<CursorGrab> {
        self.cursor_grab.take()
    }

    /// Asks the runner to put `event` into the next frame's input.
    pub fn control(&mut self, event: ControlEvent) {
        if self.control.try_reserve(1).is_err() {
            self.dropped = self.dropped.saturating_add(1);
            return;
        }
        self.control.push(event);
    }

    /// The control events asked for, in order; the list keeps its capacity.
    pub fn drain_control(&mut self) -> impl Iterator<Item = ControlEvent> + '_ {
        self.control.drain(..)
    }

    /// Control events that could not be recorded (out of memory), since the start.
    #[must_use]
    pub const fn dropped(&self) -> u64 {
        self.dropped
    }
}
