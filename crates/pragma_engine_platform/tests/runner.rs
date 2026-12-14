//! The platform runner on the scripted platform: suspend on minimize, window state, control
//! events into the next frame, cursor requests, close.

use pragma_engine_core::pragma_ecs::{EcsError, Res, ResMut};
use pragma_engine_core::pragma_platform::{
    CursorGrab, PhysicalSize, PlatformBackend, ScriptedPlatform, WindowConfig, WindowId,
};
use pragma_engine_core::pragma_runtime::prelude::*;
use pragma_engine_core::{WindowRequests, WindowState};
use pragma_engine_platform::{PlatformModule, PlatformRunner};

/// Counts frames and the minimized frames it saw; pauses and grabs the cursor in frame 2.
#[derive(Debug, Default)]
struct Seen {
    frames: u64,
    minimized: u64,
    last_size: PhysicalSize,
    paused_frames: u64,
}

fn probe(
    (state, control): (Res<WindowState>, Res<TimeControl>),
    mut seen: ResMut<Seen>,
    mut requests: ResMut<WindowRequests>,
) -> Result<(), EcsError> {
    seen.frames = seen.frames.saturating_add(1);
    if state.minimized {
        seen.minimized = seen.minimized.saturating_add(1);
    }
    if control.paused {
        seen.paused_frames = seen.paused_frames.saturating_add(1);
    }
    seen.last_size = state.size;
    if seen.frames == 2 {
        requests.control(ControlEvent::SetPaused(true));
        requests.grab_cursor(CursorGrab::Locked);
    }
    Ok(())
}

struct Probe;

impl Module for Probe {
    fn name(&self) -> &'static str {
        "test.probe"
    }

    fn build(&mut self, cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        cx.world().insert_resource(Seen::default());
        cx.add_system(Phase::Update, "probe", probe)?;
        Ok(())
    }
}

fn setup() -> Result<(ScriptedPlatform, WindowId, App), Box<dyn std::error::Error>> {
    let mut platform = ScriptedPlatform::new();
    let window = platform.create_window(&WindowConfig::new("test"))?;
    let app = App::builder(AppConfig::default().with_workers(1))?
        .module(PlatformModule::for_window(&platform, window)?)?
        .module(Probe)?
        .build()?;
    Ok((platform, window, app))
}

#[test]
fn a_minimized_window_suspends_the_frames() -> Result<(), Box<dyn std::error::Error>> {
    let (mut platform, window, mut app) = setup()?;
    // Pumps 0..3 run frames, 3..8 are minimized (a resize arrives meanwhile), 8.. run again.
    let runner = PlatformRunner::new(&mut platform, window)
        .with_frame_limit(6)
        .with_hook(move |platform, pump| {
            let _ = match pump {
                3 => platform.minimize(window),
                5 => platform.resize(window, PhysicalSize::new(320, 200)),
                8 => platform.restore(window),
                _ => Ok(()),
            };
        });
    let summary = app.run(runner)?;
    assert_eq!(summary.frames, 6);
    let seen = app.world().resource::<Seen>().ok_or("no probe")?;
    assert_eq!(seen.frames, 6);
    assert_eq!(seen.minimized, 0, "no frame runs while minimized");
    // The resize while minimized reached the first frame after the restore.
    assert_eq!(seen.last_size, PhysicalSize::new(320, 200));
    Ok(())
}

#[test]
fn requests_reach_the_next_frame_and_the_window() -> Result<(), Box<dyn std::error::Error>> {
    let (mut platform, window, mut app) = setup()?;
    let summary = app.run(PlatformRunner::new(&mut platform, window).with_frame_limit(5))?;
    assert_eq!(summary.frames, 5);
    let paused = app.world().resource::<Seen>().map(|s| s.paused_frames);
    // Asked in frame 2, applied from frame 3 on.
    assert_eq!(paused, Some(3));
    drop(app);
    let info = platform.window_info(window)?;
    assert_eq!(info.cursor_grab, CursorGrab::Locked);
    assert!(!info.cursor_visible);
    Ok(())
}

#[test]
fn closing_the_window_ends_the_app_after_the_frame() -> Result<(), Box<dyn std::error::Error>> {
    let (mut platform, window, mut app) = setup()?;
    let runner = PlatformRunner::new(&mut platform, window).with_hook(move |platform, pump| {
        if pump == 1 {
            let _ = platform.request_close(window);
        }
    });
    let summary = app.run(runner)?;
    assert!(summary.exit_requested);
    assert_eq!(summary.frames, 2);
    // The window is still open: the platform outlives the app.
    assert!(platform.window_info(window).is_ok());
    Ok(())
}
