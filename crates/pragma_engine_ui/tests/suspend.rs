//! A window out of sight, minimized (which suspends the app) or covered: the UI runs no frames for
//! nobody, and still gets what happened meanwhile with the first frame after the return.

use std::time::Duration;

use pragma_engine_core::WindowState;
use pragma_engine_core::pragma_platform::{PhysicalSize, PlatformEvent, WindowId};
use pragma_engine_core::pragma_runtime::prelude::*;
use pragma_engine_ui::{UiFrameInput, UiModule, UiStats};

fn frames(app: &mut App, input: &mut FrameInput, n: u32) -> Result<u64, RuntimeError> {
    for _ in 0..n {
        input.now = input.now.saturating_add(Duration::from_millis(16));
        app.frame(input)?;
        input.clear();
    }
    Ok(app.world().resource::<UiStats>().map_or(0, |s| s.frames))
}

#[test]
fn a_suspended_app_draws_no_ui_and_loses_no_events() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::builder(AppConfig::default().with_workers(1))?
        .module(UiModule::new())?
        .build()?;
    app.start()?;
    let mut input = FrameInput::new();
    assert_eq!(frames(&mut app, &mut input, 2)?, 2);

    input.control.push(ControlEvent::Suspend);
    input.events.send(PlatformEvent::Focused {
        window: WindowId::from_raw(1),
        focused: false,
    })?;
    assert_eq!(frames(&mut app, &mut input, 5)?, 2);

    input.control.push(ControlEvent::Resume);
    assert_eq!(frames(&mut app, &mut input, 1)?, 3);
    let events = |app: &App| {
        let input = app.world().resource::<UiFrameInput>();
        input.map(|i| i.events.len())
    };
    assert_eq!(events(&app), Some(1), "the lost focus");
    frames(&mut app, &mut input, 1)?;
    assert_eq!(events(&app), Some(0));
    assert_eq!(app.report().map(|r| r.totals.faults), Some(0));
    app.stop()?;
    Ok(())
}

#[test]
fn a_covered_window_draws_no_ui_and_loses_no_events() -> Result<(), Box<dyn std::error::Error>> {
    let window = WindowId::from_raw(1);
    let mut app = App::builder(AppConfig::default().with_workers(1))?
        .module(UiModule::new())?
        .build()?;
    let state = WindowState::new(window, PhysicalSize::new(320, 200), 1.0);
    app.world_mut().insert_resource(state);
    app.start()?;
    let mut input = FrameInput::new();
    assert_eq!(frames(&mut app, &mut input, 2)?, 2);
    // The platform module follows the window; this app has none.
    let cover = |app: &mut App, occluded: bool| {
        if let Some(state) = app.world_mut().resource_mut::<WindowState>() {
            state.occluded = occluded;
        }
    };
    cover(&mut app, true);
    input.events.send(PlatformEvent::Focused {
        window,
        focused: false,
    })?;
    assert_eq!(frames(&mut app, &mut input, 5)?, 2);
    cover(&mut app, false);
    assert_eq!(frames(&mut app, &mut input, 1)?, 3);
    let input = app.world().resource::<UiFrameInput>();
    assert_eq!(input.map(|i| i.events.len()), Some(1), "the lost focus");
    app.stop()?;
    Ok(())
}
