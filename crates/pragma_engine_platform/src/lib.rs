//! The platform integration module of the pragma engine (DECISIONS.md #2, #6).
//!
//! Two parts:
//!
//! - [`PlatformModule`] (`"pragma.platform"`): the main window in the world. At `build` it
//!   inserts [`MainWindow`] (the handles the renderer needs at `start`), [`WindowState`],
//!   [`WindowEvents`] and [`WindowRequests`]; in `First` it applies the frame's window events to
//!   [`WindowState`].
//! - [`PlatformRunner`]: the runtime runner (runtime DECISIONS #36) that owns the loop on the main
//!   thread. Every frame it pumps the platform's events, hands them to the frame as
//!   [`WindowEvents`], reads the clock into the runtime's `FrameInput` together with the control
//!   events the previous frame asked for ([`WindowRequests::control`]), runs the frame and
//!   applies the frame's window requests (the cursor grab). A close request ends the app after
//!   the frame; while the window is minimized the runner **suspends**: it runs no frames and
//!   sleeps in the platform until the window is restored.
//!
//! The runner borrows the platform, so the platform — and the OS window — outlives the app and
//! its modules' `stop` (the renderer drops its surface there). Both are generic over
//! [`PlatformBackend`]: the binaries use pragma_platform's winit backend, tests its scripted one.
//!
//! ```
//! use pragma_engine_platform::{PlatformModule, PlatformRunner};
//! use pragma_engine_core::pragma_platform::{
//!     PlatformBackend, ScriptedPlatform, WindowConfig, PhysicalSize,
//! };
//! use pragma_engine_core::pragma_runtime::prelude::*;
//!
//! let mut platform = ScriptedPlatform::new();
//! let window = platform.create_window(&WindowConfig::new("sandbox"))?;
//! let mut app = App::builder(AppConfig::default().with_workers(1))?
//!     .module(PlatformModule::for_window(&platform, window)?)?
//!     .build()?;
//! // The user closes the window after three frames.
//! let runner = PlatformRunner::new(&mut platform, window).with_hook(|platform, frame| {
//!     if frame == 3 {
//!         let _ = platform.request_close(window);
//!     }
//! });
//! let summary = app.run(runner)?;
//! assert_eq!(summary.frames, 4);
//! assert!(summary.exit_requested);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
#![forbid(unsafe_code)]

use std::fmt;
use std::time::Duration;

use pragma_engine_core::pragma_ecs::{EcsError, Res, ResMut};
use pragma_engine_core::pragma_platform::{
    PlatformBackend, PlatformError, PlatformEvent, PlatformEvents, WindowId,
};
use pragma_engine_core::pragma_runtime::prelude::{
    App, BuildCx, Clock, ControlEvent, FrameInput, Module, Phase, RunSummary, Runner, RuntimeError,
    SystemClock,
};
use pragma_engine_core::{MainWindow, WindowEvents, WindowRequests, WindowState};

/// The module's name.
pub const NAME: &str = "pragma.platform";

/// How long a suspended runner sleeps in the platform per pump.
const SUSPENDED_PUMP: Duration = Duration::from_millis(100);

/// The platform integration module. See the [crate docs](crate).
#[derive(Debug)]
pub struct PlatformModule {
    main: MainWindow,
    state: WindowState,
}

impl PlatformModule {
    /// The module for `window` of `platform`: its handles and current state.
    ///
    /// # Errors
    ///
    /// The platform's error for an unknown or closed window.
    pub fn for_window(
        platform: &impl PlatformBackend,
        window: WindowId,
    ) -> Result<Self, PlatformError> {
        let info = platform.window_info(window)?;
        let handles = platform.window_handles(window)?;
        let mut state = WindowState::new(window, info.inner_size, info.scale_factor);
        state.focused = info.focused;
        state.minimized = info.minimized;
        state.occluded = info.occluded;
        Ok(Self {
            main: MainWindow {
                id: window,
                handles,
                size: info.inner_size,
            },
            state,
        })
    }
}

impl Module for PlatformModule {
    fn name(&self) -> &'static str {
        NAME
    }

    fn build(&mut self, cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        let world = cx.world();
        world.insert_resource(self.main.clone());
        world.insert_resource(self.state);
        if !world.contains_resource::<WindowEvents>() {
            world.insert_resource(WindowEvents::default());
        }
        world.insert_resource(WindowRequests::default());
        cx.add_system(Phase::First, "window_state", window_state)?;
        Ok(())
    }
}

/// Applies the frame's window events to the window's state.
fn window_state(events: Res<WindowEvents>, mut state: ResMut<WindowState>) -> Result<(), EcsError> {
    for event in events.iter() {
        state.apply(event);
    }
    Ok(())
}

/// A hook called before every pump with the platform and the frame's index (scripted input in
/// tests).
type Hook<'p, P> = Box<dyn FnMut(&mut P, u64) + 'p>;

/// The runner of the main thread (runtime DECISIONS #36). See the [crate docs](crate).
pub struct PlatformRunner<'p, P: PlatformBackend> {
    platform: &'p mut P,
    window: WindowId,
    clock: Box<dyn Clock + 'p>,
    limit: Option<u64>,
    hook: Option<Hook<'p, P>>,
}

impl<P: PlatformBackend> fmt::Debug for PlatformRunner<'_, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlatformRunner")
            .field("window", &self.window)
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

impl<'p, P: PlatformBackend> PlatformRunner<'p, P> {
    /// A runner of `platform` with `window` as the main window, on the system clock, until the
    /// window is closed or the app asks to exit.
    pub fn new(platform: &'p mut P, window: WindowId) -> Self {
        Self {
            platform,
            window,
            clock: Box::new(SystemClock::new()),
            limit: None,
            hook: None,
        }
    }

    /// Ends the app after `frames` frames (the smoke runs of CI).
    #[must_use]
    pub fn with_frame_limit(mut self, frames: u64) -> Self {
        self.limit = Some(frames);
        self
    }

    /// Reads time from `clock` instead of the system clock.
    #[must_use]
    pub fn with_clock(mut self, clock: impl Clock + 'p) -> Self {
        self.clock = Box::new(clock);
        self
    }

    /// Calls `hook` with the platform and the frame's index before every pump.
    #[must_use]
    pub fn with_hook(mut self, hook: impl FnMut(&mut P, u64) + 'p) -> Self {
        self.hook = Some(Box::new(hook));
        self
    }
}

fn platform_error(error: PlatformError) -> RuntimeError {
    RuntimeError::custom(format_args!("pragma.platform: {error}"))
}

impl<P: PlatformBackend> Runner for PlatformRunner<'_, P> {
    fn run(mut self, app: &mut App) -> Result<RunSummary, RuntimeError> {
        let mut input = FrameInput::new();
        let mut control: Vec<ControlEvent> = Vec::new();
        let mut suspended = self
            .platform
            .window_info(self.window)
            .map_err(platform_error)?
            .minimized;
        let mut pending = PlatformEvents::new();
        let mut frames = 0_u64;
        let mut pumps = 0_u64;
        while self.limit.is_none_or(|limit| frames < limit) && !app.exit_requested() {
            if let Some(hook) = &mut self.hook {
                hook(self.platform, pumps);
            }
            pumps = pumps.saturating_add(1);
            let timeout = if suspended {
                SUSPENDED_PUMP
            } else {
                Duration::ZERO
            };
            let events = self.platform.pump(timeout).map_err(platform_error)?;
            let mut close = false;
            for event in events.iter() {
                if event.window() != Some(self.window) {
                    continue;
                }
                match event {
                    PlatformEvent::CloseRequested { .. } => close = true,
                    PlatformEvent::Minimized { .. } => suspended = true,
                    PlatformEvent::Restored { .. } => suspended = false,
                    _ => {}
                }
            }
            if pending.is_empty() {
                pending = events;
            } else {
                for timed in events.timed() {
                    pending.push(timed.time, timed.event.clone());
                }
            }
            if suspended && !close {
                // Suspended: no frames while minimized; the events wait for the next frame.
                continue;
            }
            input.clear();
            input.now = self.clock.now();
            input.control.append(&mut control);
            if close {
                input.control.push(ControlEvent::Exit);
            }
            deliver(app, pending.take());
            app.frame(&mut input)?;
            frames = frames.saturating_add(1);
            self.requests(app, &mut control)?;
        }
        let faults = app.report().map_or(0, |r| r.totals.faults);
        Ok(RunSummary::new(frames, app.exit_requested(), faults))
    }
}

impl<P: PlatformBackend> PlatformRunner<'_, P> {
    /// Applies what the frame asked of the window and keeps its control events for the next
    /// frame.
    fn requests(
        &mut self,
        app: &mut App,
        control: &mut Vec<ControlEvent>,
    ) -> Result<(), RuntimeError> {
        let Some(requests) = app.world_mut().resource_mut::<WindowRequests>() else {
            return Ok(());
        };
        control.extend(requests.drain_control());
        if let Some(grab) = requests.take_cursor_grab() {
            let visible = grab == pragma_engine_core::pragma_platform::CursorGrab::None;
            self.platform
                .set_cursor_grab(self.window, grab)
                .map_err(platform_error)?;
            self.platform
                .set_cursor_visible(self.window, visible)
                .map_err(platform_error)?;
        }
        Ok(())
    }
}

/// The frame's platform events into the world.
///
/// The runtime's `FrameInput` has no slot for a runner's events yet (the runner hook of runtime
/// M6, pulled into its E1 slice); until it has, they are handed to the world as the
/// [`WindowEvents`] resource right before the frame.
fn deliver(app: &mut App, events: PlatformEvents) {
    if let Some(frame) = app.world_mut().resource_mut::<WindowEvents>() {
        frame.replace(events);
    }
}
