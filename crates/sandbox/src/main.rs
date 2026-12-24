//! `sandbox`: the pragma engine's visual debugging scene (DECISIONS.md #5, stage E1).
//!
//! ```text
//! cargo run -p sandbox --release
//! cargo run -p sandbox -- --frames 300      # quit after 300 frames (the CI smoke run)
//! cargo run -p sandbox -- --pause-at 120    # pause the simulation at frame 120
//! cargo run -p sandbox --release -- --frames 1200 --no-vsync --layers none   # frame times, no debug layers
//! cargo run -p sandbox -- --frames 300 --lose-device 100   # lose the GPU device in frame 100, recover
//! cargo run -p sandbox --release -- --size 1920x1080   # the size of the window's area, in points
//! cargo run -p sandbox --release -- --demo target/e2   # the scripted session, captured to PNG
//! ```
//!
//! A ground, a tower and a block of falling boxes, balls and capsules — generated in code —
//! simulated by Physis and drawn with their colliders and contacts through `DebugDraw`, a grid,
//! world axes drawn by a system every frame, and a free camera. Debug panels (stage E2) float
//! over the scene: frame and phase times from the runtime's report, counters, the debug layers
//! and the simulation's controls (play / pause / step / reset / time scale). The pointer over a
//! panel is the panel's: the camera does not see it.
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

mod demo;
mod panels;
mod scene;
mod shapes;
mod stats;

use std::error::Error;
use std::process::ExitCode;

use pragma_engine::pragma_platform::{LogicalSize, PlatformBackend, PlatformConfig, WindowConfig};
use pragma_engine::prelude::*;
use pragma_engine::renderer::RenderConfig;
use pragma_platform::Platform;

/// The command line.
#[derive(Debug, Default)]
struct Args {
    frames: Option<u64>,
    pause_at: Option<u64>,
    no_vsync: bool,
    /// The size of the window's area at the start, in points (`--size`).
    size: Option<LogicalSize>,
    /// The frame in which the GPU device is lost on purpose (`--lose-device`).
    lose_device: Option<u64>,
    project: Option<std::path::PathBuf>,
    demo: Option<std::path::PathBuf>,
    /// The debug layers shown at the start (`--layers`); every layer when `None`.
    layers: Option<DebugLayers>,
}

/// The names `--layers` takes, as the panels and the number keys name the layers.
const LAYER_NAMES: [(&str, DebugLayer); 5] = [
    ("grid", DebugLayer::GRID),
    ("colliders", DebugLayer::PHYSICS_COLLIDERS),
    ("contacts", DebugLayer::PHYSICS_CONTACTS),
    ("axes", DebugLayer::GIZMOS),
    ("default", DebugLayer::DEFAULT),
];

/// `all`, `none` or a comma-separated list of [`LAYER_NAMES`].
fn layers(list: &str) -> Result<DebugLayers, String> {
    match list {
        "all" => return Ok(DebugLayers::ALL),
        "none" => return Ok(DebugLayers::NONE),
        _ => {}
    }
    let mut layers = DebugLayers::NONE;
    for name in list.split(',').filter(|n| !n.is_empty()) {
        let (_, layer) = LAYER_NAMES
            .iter()
            .find(|(known, _)| *known == name)
            .ok_or_else(|| format!("--layers: unknown layer `{name}` (all, none, grid, colliders, contacts, axes, default)"))?;
        layers.set(*layer, true);
    }
    Ok(layers)
}

/// `WIDTHxHEIGHT` in points: the size of the window's area at the start.
fn window_size(value: Option<String>) -> Result<LogicalSize, String> {
    let error = || "--size needs WIDTHxHEIGHT, as 1920x1080".to_owned();
    let value = value.ok_or_else(error)?;
    let (width, height) = value.split_once('x').ok_or_else(error)?;
    let side = |text: &str| -> Result<f64, String> {
        match text.parse::<u16>() {
            Ok(side) if side > 0 => Ok(f64::from(side)),
            _ => Err(error()),
        }
    };
    Ok(LogicalSize {
        width: side(width)?,
        height: side(height)?,
    })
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
            "--lose-device" => parsed.lose_device = Some(number("--lose-device", args.next())?),
            "--no-vsync" => parsed.no_vsync = true,
            "--size" => parsed.size = Some(window_size(args.next())?),
            "--layers" => {
                let list = args.next().ok_or("--layers needs a list of layers")?;
                parsed.layers = Some(layers(&list)?);
            }
            "--project" => {
                parsed.project = Some(args.next().ok_or("--project needs a glTF file")?.into())
            }
            "--demo" => {
                let dir = args.next().ok_or("--demo needs a directory")?;
                parsed.demo = Some(dir.into());
            }
            "--help" | "-h" => {
                return Err(
                    "usage: sandbox [--frames N] [--pause-at N] [--no-vsync] [--size WIDTHxHEIGHT] [--lose-device N] [--layers all|none|grid,colliders,contacts,axes,default] [--demo DIR] [--project FILE]"
                        .to_owned(),
                );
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
    let size = args.size.unwrap_or(LogicalSize {
        width: 1280.0,
        height: 720.0,
    });
    let window = platform
        .create_window(&WindowConfig::new("pragma.engine: sandbox").with_inner_size(size))?;
    if let Some(out) = &args.demo {
        let render = demo_render().with_device_loss_at(args.lose_device);
        return run_demo(
            args.frames,
            &mut platform,
            window,
            render,
            out,
            args.project,
        );
    }

    let render = RenderConfig::default()
        .with_vsync(!args.no_vsync)
        .with_device_loss_at(args.lose_device);
    let mut app = app(
        AppConfig::default(),
        &platform,
        window,
        render,
        args.pause_at,
    )?;
    app.world_mut()
        .insert_resource(stats::FrameSamples::new(args.frames));
    if let Some(layers) = args.layers
        && let Some(draw) = app.world_mut().resource_mut::<DebugDraw>()
    {
        *draw.layers_mut() = layers;
    }

    let mut runner = with_project(
        PlatformRunner::new(&mut platform, window),
        &mut app,
        args.project,
    )?;
    if let Some(frames) = args.frames {
        runner = runner.with_frame_limit(frames);
    }
    let summary = app.run(runner)?;
    report(&app);
    stats::report(app.world());
    Ok(summary)
}

fn with_project<'a>(
    mut runner: PlatformRunner<'a, Platform>,
    app: &mut App,
    file: Option<std::path::PathBuf>,
) -> Result<PlatformRunner<'a, Platform>, Box<dyn Error>> {
    if let Some(file) = file {
        let name = file
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("invalid project name")?;
        let root = file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new("."));
        let mut models = pragma_engine::models::Models::new(app.executor().clone(), root.into());
        app.world_mut().insert_resource(scene::ProjectPreview);
        models.open(format!("/{name}"));
        runner = runner.with_input_filter(move |app, input| {
            if let Err(e) = models.frame(app.world_mut(), input) {
                eprintln!("{e}");
            }
        });
    }
    Ok(runner)
}

/// How `--demo` renders: as fast as it can, every frame read back.
fn demo_render() -> RenderConfig {
    RenderConfig::default().with_vsync(false).with_capture(true)
}

/// The scripted session of `--demo`: the window, the panels and the pointer, captured to PNG.
fn run_demo(
    limit: Option<u64>,
    platform: &mut Platform,
    window: pragma_engine::pragma_platform::WindowId,
    render: RenderConfig,
    out: &std::path::Path,
    file: Option<std::path::PathBuf>,
) -> Result<RunSummary, Box<dyn Error>> {
    let scale = platform.window_info(window)?.scale_factor;
    let targets = panels::DemoTargets::default();
    let mut script = demo::Script::new(window, targets.clone(), scale);
    let resizes = script.resizes();
    let (capture, writer) = demo::capture_module(out, script.shots())?;
    let builder = App::builder(AppConfig::default())?;
    let mut app = pragma_engine::modules(builder, &*platform, window, render)?
        .module(scene::SandboxModule::new(None, Some(targets)))?
        .module(capture)?
        .build()?;
    // The frames read back arrive a frame or two later: a few more frames at the end.
    let frames = limit.unwrap_or_else(|| demo::script_frames().saturating_add(4));
    println!(
        "sandbox demo: {frames} frames at {} per second into {}",
        demo::FPS,
        out.display()
    );
    let runner = with_project(PlatformRunner::new(platform, window), &mut app, file)?;
    let summary = app.run(
        runner
            .with_frame_limit(frames)
            .with_clock(demo::fixed_clock())
            .with_script(move |frame, events| script.frame(frame, events))
            .with_hook(move |platform, _| demo::apply_resize(platform, window, &resizes)),
    )?;
    report(&app);
    drop(app);
    let written = writer
        .join()
        .map_err(|_| "the demo writer panicked")?
        .map_err(|e| format!("the demo writer: {e}"))?;
    println!("sandbox demo: {written} frames written");
    if written == 0 {
        return Err("no frame was captured".into());
    }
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
        .module(scene::SandboxModule::new(pause_at, None))?
        .build()?)
}

/// What the frames did, from the runtime's and the modules' reports.
fn report(app: &App) {
    if let Some(stats) = app.world().resource::<RenderStats>() {
        let counters = stats.last.as_ref().map(|r| r.counters);
        println!(
            "sandbox: {} frames presented, {} skipped, {} render warnings, {} devices recovered; last frame {:?}",
            stats.presented, stats.skipped, stats.warnings, stats.recoveries, counters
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
        ButtonState, KeyCode as Key, KeyEvent, LogicalKey, PhysicalKey, PhysicalPosition,
        PhysicalSize, ScriptedPlatform,
    };
    use pragma_engine::renderer::RenderBackend;

    use super::*;

    #[test]
    fn a_window_size_is_two_positive_numbers() {
        let parse = |text: &str| window_size(Some(text.to_owned()));
        let size = parse("1920x1080").unwrap();
        assert_eq!((size.width, size.height), (1920.0, 1080.0));
        for wrong in [
            "", "1920", "x", "1920x", "0x1080", "-1x5", "1e3x5", "70000x5", "1x2x3",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        assert!(window_size(None).is_err());
    }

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

    /// The sandbox with its panels' targets, on the null backend and a scripted window.
    fn ui_app(
        platform: &ScriptedPlatform,
        window: pragma_engine::pragma_platform::WindowId,
    ) -> Result<(App, panels::DemoTargets), Box<dyn Error>> {
        let render = RenderConfig::new(RenderBackend::Null {
            width: 64,
            height: 48,
        })
        .with_capture(true);
        let targets = panels::DemoTargets::default();
        let builder = App::builder(AppConfig::default().with_workers(2))?;
        let app = pragma_engine::modules(builder, platform, window, render)?
            .module(scene::SandboxModule::new(None, Some(targets.clone())))?
            .build()?;
        Ok((app, targets))
    }

    /// What a frame of a scripted session does to the platform before its pump.
    type Act = Box<dyn FnMut(&mut ScriptedPlatform, pragma_engine::pragma_platform::WindowId)>;

    /// Runs one frame per action, then `idle` frames, a fixed step each.
    fn session(
        platform: &mut ScriptedPlatform,
        window: pragma_engine::pragma_platform::WindowId,
        app: &mut App,
        clock: &Arc<AtomicU64>,
        mut acts: Vec<Act>,
        idle: u64,
    ) -> Result<(), RuntimeError> {
        let time = Arc::clone(clock);
        let count = u64::try_from(acts.len()).unwrap_or(u64::MAX);
        PlatformRunner::new(platform, window)
            .with_frame_limit(count.saturating_add(idle))
            .with_clock(move || {
                let step = u64::try_from(FRAME.as_nanos()).unwrap_or(u64::MAX);
                Duration::from_nanos(time.fetch_add(step, Ordering::Relaxed).saturating_add(step))
            })
            .with_hook(move |platform, frame| {
                let index = usize::try_from(frame).unwrap_or(usize::MAX);
                if let Some(act) = acts.get_mut(index) {
                    act(platform, window);
                }
            })
            .run(app)?;
        Ok(())
    }

    /// The pointer onto the center of a panel's widget (in physical pixels at `scale`), a
    /// click of `button`.
    fn click_at(
        targets: &panels::DemoTargets,
        name: &str,
        scale: f64,
        button: MouseButton,
    ) -> Vec<Act> {
        let rect = targets.rect(name);
        let at = rect.map(|r| {
            let c = r.center();
            (f64::from(c.x) * scale, f64::from(c.y) * scale)
        });
        let button = match button {
            MouseButton::Right => pragma_engine::pragma_platform::MouseButton::Right,
            _ => pragma_engine::pragma_platform::MouseButton::Left,
        };
        let moved: Act = Box::new(move |p, w| {
            if let Some((x, y)) = at {
                let _ = p.cursor_moved(w, PhysicalPosition { x, y });
            }
        });
        let down: Act = Box::new(move |p, w| {
            let _ = p.mouse_button(w, button, ButtonState::Pressed);
        });
        let up: Act = Box::new(move |p, w| {
            let _ = p.mouse_button(w, button, ButtonState::Released);
        });
        vec![moved, down, up]
    }

    fn sandbox<T>(app: &App, f: impl FnOnce(&scene::Sandbox) -> T) -> Option<T> {
        app.world().resource::<scene::Sandbox>().map(|s| f(&s))
    }

    #[test]
    fn panels_drive_the_simulation_and_take_the_pointer() -> Result<(), Box<dyn Error>> {
        let mut platform = ScriptedPlatform::new();
        let window = platform.create_window(&WindowConfig::new("sandbox"))?;
        let (mut app, targets) = ui_app(&platform, window)?;
        app.start()?;
        let clock = Arc::new(AtomicU64::new(0));
        let run = |platform: &mut ScriptedPlatform, app: &mut App, acts: Vec<Act>| {
            session(platform, window, app, &clock, acts, 4)
        };
        // The panels are laid out and record their widgets.
        run(&mut platform, &mut app, Vec::new())?;
        assert!(targets.rect("pause").is_some(), "{targets:?}");
        let ui = app
            .world()
            .resource::<UiStats>()
            .map(|s| s.clone())
            .ok_or("no UI stats")?;
        assert!(
            ui.frames >= 4 && ui.nodes > 40 && ui.frames_sent > 0,
            "{ui:?}"
        );
        assert!(
            ui.pages_created > 0,
            "the glyph atlas went to the renderer: {ui:?}"
        );

        // Pause from the panel: nothing steps any more.
        run(
            &mut platform,
            &mut app,
            click_at(&targets, "pause", 1.0, MouseButton::Left),
        )?;
        assert_eq!(sandbox(&app, |s| s.paused), Some(true));
        let paused = steps(&app);
        run(&mut platform, &mut app, Vec::new())?;
        assert_eq!(steps(&app), paused);
        // The pointer is over a panel: the UI has it.
        assert_eq!(
            app.world().resource::<UiCapture>().map(|c| c.pointer),
            Some(true)
        );

        // Step: exactly one fixed step, still paused.
        run(
            &mut platform,
            &mut app,
            click_at(&targets, "step", 1.0, MouseButton::Left),
        )?;
        assert_eq!(steps(&app), paused + 1);
        assert_eq!(sandbox(&app, |s| s.paused), Some(true));

        // A debug layer off.
        run(
            &mut platform,
            &mut app,
            click_at(&targets, "colliders", 1.0, MouseButton::Left),
        )?;
        let shown = |app: &App, layer| {
            app.world()
                .resource::<DebugDraw>()
                .map(|d| d.is_shown(layer))
        };
        assert_eq!(shown(&app, DebugLayer::PHYSICS_COLLIDERS), Some(false));
        assert_eq!(shown(&app, DebugLayer::GRID), Some(true));

        // The time scale.
        run(
            &mut platform,
            &mut app,
            click_at(&targets, "x0.25", 1.0, MouseButton::Left),
        )?;
        assert_eq!(sandbox(&app, |s| s.scale), Some(0.25));
        let scale = app.world().resource::<FrameTime>().map(|t| t.scale);
        assert_eq!(scale, Some(0.25));

        // The right button over a panel does not turn the camera.
        let mut acts = click_at(&targets, "camera", 1.0, MouseButton::Right);
        acts.truncate(2); // still held
        run(&mut platform, &mut app, acts)?;
        assert_eq!(sandbox(&app, |s| s.looking), Some(false));
        run(
            &mut platform,
            &mut app,
            click_at(&targets, "camera", 1.0, MouseButton::Right).split_off(2),
        )?;

        // Over the scene, the pointer and the right button are the camera's.
        let size = app
            .world()
            .resource::<WindowState>()
            .map(|w| w.size)
            .ok_or("no window")?;
        let (x, y) = (f64::from(size.width) * 0.5, f64::from(size.height) * 0.6);
        let acts: Vec<Act> = vec![
            Box::new(move |p, w| {
                let _ = p.cursor_moved(w, PhysicalPosition { x, y });
            }),
            Box::new(|p, w| {
                let _ = p.mouse_button(
                    w,
                    pragma_engine::pragma_platform::MouseButton::Right,
                    ButtonState::Pressed,
                );
            }),
        ];
        run(&mut platform, &mut app, acts)?;
        assert_eq!(
            app.world().resource::<UiCapture>().map(|c| c.pointer),
            Some(false)
        );
        assert_eq!(sandbox(&app, |s| s.looking), Some(true));
        let release: Vec<Act> = vec![Box::new(|p, w| {
            let _ = p.mouse_button(
                w,
                pragma_engine::pragma_platform::MouseButton::Right,
                ButtonState::Released,
            );
        })];
        run(&mut platform, &mut app, release)?;

        // A DPI change: the UI lays out again for the logical size; the panels follow.
        let before = app
            .world()
            .resource::<UiStats>()
            .map(|s| s.viewport)
            .ok_or("no stats")?;
        let dpi: Vec<Act> = vec![Box::new(|p, w| {
            let _ = p.set_scale_factor(w, 2.0);
        })];
        run(&mut platform, &mut app, dpi)?;
        let ui = app
            .world()
            .resource::<UiStats>()
            .map(|s| s.clone())
            .ok_or("no stats")?;
        assert_eq!(ui.scale_factor, 2.0);
        // The platform keeps the logical size: twice the pixels, the same layout.
        assert!((ui.viewport.0 - before.0).abs() < 1.0, "{before:?} {ui:?}");
        assert_eq!(ui.layout_size, (2560, 1440));
        // A raw change of the scale factor alone (a window that keeps its pixels).
        let raw: Vec<Act> = vec![Box::new(|p, w| {
            p.push_event(
                pragma_engine::pragma_platform::PlatformEvent::ScaleFactorChanged {
                    window: w,
                    scale_factor: 3.0,
                },
            );
        })];
        run(&mut platform, &mut app, raw)?;
        let ui = app
            .world()
            .resource::<UiStats>()
            .map(|s| s.clone())
            .ok_or("no stats")?;
        let window = app
            .world()
            .resource::<WindowState>()
            .map(|w| *w)
            .ok_or("no window")?;
        assert_eq!((ui.scale_factor, window.scale_factor), (3.0, 3.0));
        assert!((ui.viewport.0 - 2560.0 / 3.0).abs() < 0.5, "{ui:?}");
        run(
            &mut platform,
            &mut app,
            click_at(&targets, "x1", 3.0, MouseButton::Left),
        )?;
        assert_eq!(sandbox(&app, |s| s.scale), Some(1.0));

        // A resize: the UI's layout size follows the window.
        let resize: Vec<Act> = vec![Box::new(|p, w| {
            let _ = p.resize(
                w,
                PhysicalSize {
                    width: 2400,
                    height: 1500,
                },
            );
        })];
        run(&mut platform, &mut app, resize)?;
        let ui = app
            .world()
            .resource::<UiStats>()
            .map(|s| s.clone())
            .ok_or("no stats")?;
        assert_eq!(ui.layout_size, (2400, 1500));
        assert!((ui.viewport.0 - 800.0).abs() < 0.5, "{ui:?}");
        run(
            &mut platform,
            &mut app,
            click_at(&targets, "colliders", 3.0, MouseButton::Left),
        )?;
        assert_eq!(shown(&app, DebugLayer::PHYSICS_COLLIDERS), Some(true));

        // The renderer drew the UI layer and read the capture mirror back without a fault.
        let counters = app
            .world()
            .resource::<RenderStats>()
            .and_then(|stats| stats.last.as_ref().map(|r| r.counters))
            .ok_or("no report")?;
        assert!(counters.ui_batches > 0, "{counters:?}");
        assert_eq!(app.report().map(|r| r.totals.faults), Some(0));
        assert!(app.lifecycle_faults().is_empty());
        app.stop()?;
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

        // N runs exactly one fixed step and stays paused.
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
