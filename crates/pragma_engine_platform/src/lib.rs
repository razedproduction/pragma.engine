//! The platform integration module of the pragma engine (DECISIONS.md #2, #6).
//!
//! Two parts:
//!
//! - [`PlatformModule`] (`"pragma.platform"`): the main window in the world. At `build` it
//!   inserts [`MainWindow`] (the handles the renderer needs at `start`), [`WindowState`] and
//!   [`WindowRequests`]; in `First` it applies the frame's platform events to [`WindowState`].
//! - [`PlatformRunner`]: the runtime runner (runtime DECISIONS #36) that owns the loop on the main
//!   thread. Every frame it pumps the platform's events and puts them, the clock's reading and
//!   the control events the previous frame asked for ([`WindowRequests::control`]) into the
//!   runtime's `FrameInput` (the events reach systems as `EventReader<PlatformEvent>`), runs the
//!   frame and applies the frame's window requests (the cursor grab). A close request ends the
//!   app after the frame. A minimized window **suspends** the app (`ControlEvent::Suspend`: the
//!   simulation pauses and the render stage does not run) and the runner sleeps in the platform
//!   between frames; a restore resumes it.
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

use pragma_engine_core::pragma_ecs::{EcsError, EventReader, ResMut};
use pragma_engine_core::pragma_platform::{
    PlatformBackend, PlatformError, PlatformEvent, WindowId,
};
use pragma_engine_core::pragma_runtime::prelude::{
    App, BuildCx, Clock, ControlEvent, FrameInput, Module, Phase, RunSummary, Runner, RuntimeError,
    SystemClock,
};
use pragma_engine_core::{MainWindow, WindowRequests, WindowState, register_platform_events};

/// The module's name.
pub const NAME: &str = "pragma.platform";

/// How long a suspended runner sleeps in the platform per frame.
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
        register_platform_events(world);
        world.insert_resource(WindowRequests::default());
        cx.add_system(Phase::First, "window_state", window_state)?;
        Ok(())
    }
}

/// Applies the frame's window events to the window's state.
fn window_state(
    mut events: EventReader<PlatformEvent>,
    mut state: ResMut<WindowState>,
) -> Result<(), EcsError> {
    for event in events.read() {
        state.apply(event);
    }
    Ok(())
}

/// A hook called before every pump with the platform and the frame's index (scripted input in
/// tests).
type Hook<'p, P> = Box<dyn FnMut(&mut P, u64) + 'p>;

/// A script of synthetic events: called after every pump with the frame's index, it appends
/// events that enter the frame after the platform's own (scripted demos on a real window).
type Script<'p> = Box<dyn FnMut(u64, &mut Vec<PlatformEvent>) + 'p>;

/// A filter of the frame's input: called with the app and the filled `FrameInput` right before
/// `App::frame` (the editor's recording and replay).
type InputFilter<'p> = Box<dyn FnMut(&mut App, &mut FrameInput) + 'p>;

/// The runner of the main thread (runtime DECISIONS #36). See the [crate docs](crate).
pub struct PlatformRunner<'p, P: PlatformBackend> {
    platform: &'p mut P,
    window: WindowId,
    clock: Box<dyn Clock + 'p>,
    input_hook: Option<InputHook<'p>>,
    limit: Option<u64>,
    hook: Option<Hook<'p, P>>,
    script: Option<Script<'p>>,
    filter: Option<InputFilter<'p>>,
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
            input_hook: None,
            hook: None,
            script: None,
            filter: None,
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

    /// Calls `script` with the frame's index after every pump: the events it appends enter the
    /// frame after the platform's own, as if the platform had sent them (synthetic pointer and
    /// keyboard input, scale factor changes). Every event goes through the same path as a real
    /// one: `FrameInput::events`, the window state, input and UI.
    #[must_use]
    pub fn with_script(mut self, script: impl FnMut(u64, &mut Vec<PlatformEvent>) + 'p) -> Self {
        self.script = Some(Box::new(script));
        self
    }

    /// Adds external results, such as finished asset loads, to each frame's input before the
    /// input filter, so a recording filter captures them.
    #[must_use]
    pub fn with_input(
        mut self,
        hook: impl FnMut(&mut FrameInput, u64) -> Result<(), RuntimeError> + 'p,
    ) -> Self {
        self.input_hook = Some(Box::new(hook));
        self
    }

    /// Calls `filter` with the app and the frame's input once the runner filled it (the clock's
    /// reading, the control events, the platform's and the script's events), right before
    /// `App::frame`. The filter may record the input or change it: the editor records the frames
    /// of a play session and serves the frames of its replay here
    /// (`pragma_engine_editor::runner_input`).
    ///
    /// ```
    /// use pragma_engine_platform::PlatformRunner;
    /// use pragma_engine_core::pragma_platform::{PlatformBackend, ScriptedPlatform, WindowConfig};
    /// use pragma_engine_core::pragma_runtime::prelude::*;
    ///
    /// let mut platform = ScriptedPlatform::new();
    /// let window = platform.create_window(&WindowConfig::new("filtered"))?;
    /// let mut app = App::builder(AppConfig::default().with_workers(1))?.build()?;
    /// let mut seen = 0_u32;
    /// let runner = PlatformRunner::new(&mut platform, window)
    ///     .with_frame_limit(3)
    ///     .with_input_filter(|_app, input| {
    ///         seen += 1;
    ///         input.control.push(ControlEvent::SetPaused(true));
    ///     });
    /// app.run(runner)?;
    /// assert_eq!(seen, 3);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn with_input_filter(mut self, filter: impl FnMut(&mut App, &mut FrameInput) + 'p) -> Self {
        self.filter = Some(Box::new(filter));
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
        let mut suspended = false;
        if self
            .platform
            .window_info(self.window)
            .map_err(platform_error)?
            .minimized
        {
            suspended = true;
            control.push(ControlEvent::Suspend);
        }
        let mut frames = 0_u64;
        let mut scripted = Vec::new();
        while self.limit.is_none_or(|limit| frames < limit) && !app.exit_requested() {
            if let Some(hook) = &mut self.hook {
                hook(self.platform, frames);
            }
            // A suspended app still runs frames (to see the restore), but sleeps in the platform.
            let timeout = if suspended {
                SUSPENDED_PUMP
            } else {
                Duration::ZERO
            };
            let events = self.platform.pump(timeout).map_err(platform_error)?;
            input.clear();
            input.now = self.clock.now();
            input.control.append(&mut control);
            scripted.clear();
            if let Some(script) = &mut self.script {
                script(frames, &mut scripted);
            }
            for event in events.iter().chain(scripted.iter()) {
                if event.window() == Some(self.window) {
                    match event {
                        PlatformEvent::CloseRequested { .. } => {
                            input.control.push(ControlEvent::Exit);
                        }
                        PlatformEvent::Minimized { .. } if !suspended => {
                            suspended = true;
                            input.control.push(ControlEvent::Suspend);
                        }
                        PlatformEvent::Restored { .. } if suspended => {
                            suspended = false;
                            input.control.push(ControlEvent::Resume);
                        }
                        _ => {}
                    }
                }
                input.events.send(event.clone())?;
            }
            if let Some(hook) = &mut self.input_hook {
                hook(&mut input, frames)?;
            }
            if let Some(filter) = &mut self.filter {
                filter(app, &mut input);
            }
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
type InputHook<'p> = Box<dyn FnMut(&mut FrameInput, u64) -> Result<(), RuntimeError> + 'p>;
