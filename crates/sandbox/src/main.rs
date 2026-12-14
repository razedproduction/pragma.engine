//! `sandbox`: the pragma engine's visual debugging scene (DECISIONS.md #5, stage E1).
//!
//! ```text
//! cargo run -p sandbox --release
//! cargo run -p sandbox -- --frames 300      # quit after 300 frames (the CI smoke run)
//! cargo run -p sandbox -- --pause-at 120    # pause the simulation at frame 120
//! ```
//!
//! A ground, a tower and a block of falling boxes, balls and capsules — generated in code —
//! simulated by Physis and drawn with their colliders and contacts through `DebugDraw`, a grid,
//! world axes drawn by a system every frame, and a free camera.
//!
//! | Keys | |
//! |---|---|
//! | right mouse button + mouse | look around |
//! | W A S D, Q E (Shift: faster) | fly |
//! | Tab | fly / orbit camera (orbit: the wheel zooms) |
//! | Space or P | pause / resume the simulation |
//! | N or . | single step (pauses first) |
//! | [ ] \ | half / double / normal time scale |
//! | 1 2 3 4 5 | debug layers: grid, colliders, contacts, axes, default |
//! | R | reset the scene |
//! | Esc | quit |
//!
//! Errors end the sandbox with a message and a non-zero status, never a panic (DECISIONS.md #8).
#![forbid(unsafe_code)]

mod scene;
mod shapes;

use std::error::Error;
use std::process::ExitCode;

use pragma_engine::pragma_platform::{PlatformBackend, PlatformConfig, WindowConfig};
use pragma_engine::prelude::*;
use pragma_engine::renderer::RenderConfig;
use pragma_platform::Platform;

/// The command line.
#[derive(Debug, Default)]
struct Args {
    frames: Option<u64>,
    pause_at: Option<u64>,
    no_vsync: bool,
}

fn args() -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut args = std::env::args().skip(1);
    let number = |name: &str, value: Option<String>| -> Result<u64, String> {
        value
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| format!("{name} needs a number of frames"))
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--frames" => parsed.frames = Some(number("--frames", args.next())?),
            "--pause-at" => parsed.pause_at = Some(number("--pause-at", args.next())?),
            "--no-vsync" => parsed.no_vsync = true,
            "--help" | "-h" => {
                return Err("usage: sandbox [--frames N] [--pause-at N] [--no-vsync]".to_owned());
            }
            other => return Err(format!("unknown argument `{other}` (try --help)")),
        }
    }
    Ok(parsed)
}

fn main() -> ExitCode {
    match run() {
        Ok(summary) => {
            println!(
                "sandbox: {} frames, {} faults, closed cleanly",
                summary.frames, summary.faults
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("sandbox: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<RunSummary, Box<dyn Error>> {
    let args = args()?;
    let mut platform = Platform::new(&PlatformConfig::default().with_app_id("pragma-sandbox"))?;
    let window = platform.create_window(&WindowConfig::new("pragma.engine: sandbox"))?;

    let render = RenderConfig::default().with_vsync(!args.no_vsync);
    let mut app = app(
        AppConfig::default(),
        &platform,
        window,
        render,
        args.pause_at,
    )?;

    let mut runner = PlatformRunner::new(&mut platform, window);
    if let Some(frames) = args.frames {
        runner = runner.with_frame_limit(frames);
    }
    let summary = app.run(runner)?;
    report(&app);
    Ok(summary)
}

/// The sandbox's app: the engine's modules and the sandbox's.
fn app(
    config: AppConfig,
    platform: &impl PlatformBackend,
    window: pragma_engine::pragma_platform::WindowId,
    render: RenderConfig,
    pause_at: Option<u64>,
) -> Result<App, EngineError> {
    let builder = App::builder(config)?;
    Ok(pragma_engine::modules(builder, platform, window, render)?
        .module(scene::SandboxModule::new(pause_at))?
        .build()?)
}

/// What the frames did, from the runtime's and the modules' reports.
fn report(app: &App) {
    if let Some(stats) = app.world().resource::<RenderStats>() {
        let counters = stats.last.as_ref().map(|r| r.counters);
        println!(
            "sandbox: {} frames presented, {} skipped, {} render warnings; last frame {:?}",
            stats.presented, stats.skipped, stats.warnings, counters
        );
    }
    if let Some(stats) = app.world().resource::<PhysicsStats>() {
        println!(
            "sandbox: {} physics steps, {} bodies, {} contacts",
            stats.steps, stats.bodies, stats.contacts
        );
    }
    for fault in app.lifecycle_faults() {
        eprintln!("sandbox: fault {fault:?}");
    }
    if let Some(report) = app.report() {
        for fault in &report.faults {
            eprintln!("sandbox: fault {fault:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use pragma_engine::pragma_platform::{
        ButtonState, KeyCode as Key, KeyEvent, LogicalKey, PhysicalKey, ScriptedPlatform,
    };
    use pragma_engine::renderer::RenderBackend;

    use super::*;

    const FRAME: Duration = Duration::from_nanos(16_666_667);

    /// Runs `frames` frames of exactly one fixed step each, pressing `key` in the first one.
    fn frames(
        platform: &mut ScriptedPlatform,
        window: pragma_engine::pragma_platform::WindowId,
        app: &mut App,
        clock: &Arc<AtomicU64>,
        frames: u64,
        key: Option<Key>,
    ) -> Result<(), RuntimeError> {
        let time = Arc::clone(clock);
        PlatformRunner::new(platform, window)
            .with_frame_limit(frames)
            .with_clock(move || {
                let step = u64::try_from(FRAME.as_nanos()).unwrap_or(u64::MAX);
                Duration::from_nanos(time.fetch_add(step, Ordering::Relaxed).saturating_add(step))
            })
            .with_hook(move |platform, pump| {
                let Some(key) = key else { return };
                let state = match pump {
                    0 => ButtonState::Pressed,
                    1 => ButtonState::Released,
                    _ => return,
                };
                let event = KeyEvent::new(PhysicalKey::Code(key), LogicalKey::Unidentified, state);
                let _ = platform.key(window, event);
            })
            .run(app)?;
        Ok(())
    }

    fn steps(app: &App) -> u64 {
        app.world()
            .resource::<PhysicsStats>()
            .map_or(0, |s| s.steps)
    }

    #[test]
    fn pause_and_single_step_work() -> Result<(), Box<dyn Error>> {
        let mut platform = ScriptedPlatform::new();
        let window = platform.create_window(&WindowConfig::new("sandbox"))?;
        let render = RenderConfig::new(RenderBackend::Null {
            width: 64,
            height: 48,
        });
        let mut app = app(
            AppConfig::default().with_workers(2),
            &platform,
            window,
            render,
            None,
        )?;
        app.start()?;
        let clock = Arc::new(AtomicU64::new(0));

        frames(&mut platform, window, &mut app, &clock, 10, None)?;
        let running = steps(&app);
        assert!(running >= 8, "{running}");

        // Space pauses: the request enters the next frame, then nothing steps.
        frames(&mut platform, window, &mut app, &clock, 3, Some(Key::Space))?;
        let paused = steps(&app);
        frames(&mut platform, window, &mut app, &clock, 10, None)?;
        assert_eq!(steps(&app), paused, "a paused world does not step");

        // N runs exactly one frame of simulated time (one fixed step here), then pauses again.
        frames(&mut platform, window, &mut app, &clock, 10, Some(Key::KeyN))?;
        assert_eq!(steps(&app), paused + 1);
        frames(&mut platform, window, &mut app, &clock, 10, Some(Key::KeyN))?;
        assert_eq!(steps(&app), paused + 2);

        // Space resumes.
        frames(
            &mut platform,
            window,
            &mut app,
            &clock,
            10,
            Some(Key::Space),
        )?;
        assert!(steps(&app) > paused + 5);

        // Everything was drawn: the scene, the colliders and the grid, without a fault.
        let counters = app
            .world()
            .resource::<RenderStats>()
            .and_then(|stats| stats.last.as_ref().map(|r| r.counters))
            .ok_or("no report")?;
        assert!(counters.instances > 30, "{counters:?}");
        assert!(counters.debug_lines > 1000, "{counters:?}");
        assert_eq!(app.report().map(|r| r.totals.faults), Some(0));
        app.stop()?;
        Ok(())
    }
}
