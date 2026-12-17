//! `pragma-editor`: the pragma editor (stage E3, DECISIONS.md #24–#27).
//!
//! ```text
//! cargo run -p pragma-editor --release
//! cargo run -p pragma-editor -- --frames 300       # quit after 300 frames (the CI smoke run)
//! cargo run -p pragma-editor --release -- --demo target/e3   # the scripted session, captured
//! ```
//!
//! The app is the engine's modules (platform, input, physics, renderer, UI), pragma.component-
//! editor's `EditorModule` and the engine's side of the editor (`pragma_engine_editor`: the
//! viewport contract over the renderer, the editor's frame inside the UI frame), with a default
//! scene of named primitives under physics. The window is the editor's docked UI: the menu bar
//! and the toolbar, the hierarchy, the scene view (a render texture of the renderer), the
//! inspector over the runtime's type registry, the log of `tracing` events and the frame stats.
//!
//! | In the scene view | |
//! |---|---|
//! | left click | select (Shift adds, Ctrl toggles); on a gizmo handle: drag it |
//! | right button + mouse | orbit; with W A S D Q E: fly |
//! | middle button, wheel | pan, dolly |
//! | W / E | translate / rotate gizmo |
//! | F | focus on the selection |
//! | Ctrl+Z, Ctrl+Y | undo, redo |
//! | Esc | cancel a drag, clear the selection |
//!
//! The simulation starts paused (editing); the toolbar plays, pauses and steps it, Stop puts the
//! scene back as it was before Play, and the timeline replays the session's recorded frames (the
//! runner's input filter, `pragma_engine_editor::runner_input`, DECISIONS.md #30). Errors end
//! the editor with a message and a non-zero status, never a panic (DECISIONS.md #8).
#![forbid(unsafe_code)]

mod capture;
mod demo;
mod project;
mod scene;
mod shapes;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use pragma_engine::pragma_math::Vec3;
use pragma_engine::pragma_platform::{
    LogicalSize, PlatformBackend, PlatformConfig, WindowConfig, WindowId,
};
use pragma_engine::prelude::*;
use pragma_engine::renderer::RenderConfig;
use pragma_engine_editor::EditorUiModule;
use pragma_engine_editor::pragma_editor::core::{EditorCamera, LogBuffer, LogFilter};
use pragma_engine_editor::pragma_editor::{Editor, EditorModule};
use pragma_platform::Platform;
use tracing_subscriber::Layer;
use tracing_subscriber::filter::{LevelFilter, filter_fn};
use tracing_subscriber::layer::SubscriberExt;

/// The command line.
#[derive(Debug, Default)]
struct Args {
    frames: Option<u64>,
    no_vsync: bool,
    demo: Option<PathBuf>,
    project: Option<PathBuf>,
    import: Option<PathBuf>,
}

fn args() -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--project" => parsed.project = Some(args.next().ok_or("missing project")?.into()),
            "--import" => parsed.import = Some(args.next().ok_or("missing model")?.into()),
            "--frames" => {
                let n = args.next().and_then(|v| v.parse().ok());
                parsed.frames = Some(n.ok_or("--frames needs a number of frames")?);
            }
            "--no-vsync" => parsed.no_vsync = true,
            "--demo" => {
                let dir = args.next().ok_or("--demo needs a directory")?;
                parsed.demo = Some(dir.into());
            }
            "--help" | "-h" => {
                return Err(
                    "usage: pragma-editor [--project DIR] [--import FILE] [--frames N] [--no-vsync] [--demo DIR]".to_owned(),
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
                "pragma-editor: {} frames, {} faults, closed cleanly",
                summary.frames, summary.faults
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("pragma-editor: {err}");
            ExitCode::FAILURE
        }
    }
}

/// The editor with the default scene's camera and bounds.
fn editor() -> Editor {
    let mut editor = Editor::new();
    scene::templates(&mut editor);
    editor.bounds = scene::bounds;
    editor.camera = EditorCamera::new(Vec3::new(0.0, 1.0, 0.0), 30.0, -24.0, 12.5);
    editor
}

/// The `tracing` subscriber: the editor's log panel (debug and above, without the GPU stack's
/// chatter) and stderr (info and above).
fn install_log(log: &LogBuffer) -> Result<(), Box<dyn Error>> {
    let quiet = |target: &str| {
        ["wgpu", "naga", "winit", "calloop", "sctk"]
            .iter()
            .any(|p| target.starts_with(p))
    };
    let panel = log
        .layer()
        .with_filter(LevelFilter::DEBUG)
        .with_filter(filter_fn(move |m| {
            !quiet(m.target()) || *m.level() <= tracing::Level::WARN
        }));
    let stderr = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_filter(LevelFilter::INFO)
        .with_filter(filter_fn(move |m| {
            !quiet(m.target()) || *m.level() <= tracing::Level::WARN
        }));
    let subscriber = tracing_subscriber::registry().with(panel).with(stderr);
    tracing::subscriber::set_global_default(subscriber)?;
    Ok(())
}

fn run() -> Result<RunSummary, Box<dyn Error>> {
    let args = args()?;
    let mut editor = editor();
    let root = args.project.unwrap_or_else(|| PathBuf::from("./project"));
    std::fs::create_dir_all(&root)?;
    if let Some(file) = args.import {
        editor.request(pragma_engine_editor::pragma_editor::core::EditorRequest::Import(file));
    }
    install_log(&editor.log)?;
    let mut platform = Platform::new(&PlatformConfig::default().with_app_id("pragma-editor"))?;
    let size = LogicalSize {
        width: 1280.0,
        height: 800.0,
    };
    let window = platform
        .create_window(&WindowConfig::new("pragma.engine: editor").with_inner_size(size))?;
    if let Some(out) = &args.demo {
        return run_demo(&mut platform, window, editor, out, root);
    }
    let render = RenderConfig::default().with_vsync(!args.no_vsync);
    let mut app = app(
        AppConfig::default(),
        &platform,
        window,
        render,
        editor,
        None,
    )?;
    let mut project = project::Project::new(&app, root);
    let mut runner = PlatformRunner::new(&mut platform, window)
        .with_input_filter(move |app, input| project.frame(app, input));
    if let Some(frames) = args.frames {
        runner = runner.with_frame_limit(frames);
    }
    let summary = app.run(runner)?;
    report(&app);
    Ok(summary)
}

/// The runner's input filter: the editor records the frames of a play session and serves the
/// frames of its replay (`pragma_engine_editor::runner_input`).
fn editor_input(app: &mut App, input: &mut FrameInput) {
    pragma_engine_editor::runner_input(app.world_mut(), input);
}

/// The editor's app: the engine's modules, the editor, the default scene; with `targets`, the
/// demo's panel that records where the script aims.
fn app(
    config: AppConfig,
    platform: &impl PlatformBackend,
    window: WindowId,
    render: RenderConfig,
    editor: Editor,
    demo: Option<(demo::Targets, capture::CaptureModule)>,
) -> Result<App, EngineError> {
    let builder = App::builder(config)?;
    let mut builder = pragma_engine::modules(builder, platform, window, render)?
        .module(EditorModule::new(editor))?
        .module(EditorUiModule::new())?
        .module(scene::SceneModule)?;
    if let Some((targets, capture)) = demo {
        builder = builder.module(DemoPanel(Some(targets)))?.module(capture)?;
    }
    Ok(builder.build()?)
}

/// The demo's UI panel, drawn after the editor's (it reads the editor's last nodes).
#[derive(Debug)]
struct DemoPanel(Option<demo::Targets>);

impl Module for DemoPanel {
    fn name(&self) -> &'static str {
        "pragma-editor.demo"
    }

    fn dependencies(&self) -> &[Dependency] {
        const DEPENDENCIES: &[Dependency] = &[
            Dependency::required(pragma_engine_editor::NAME),
            Dependency::required(scene::NAME),
        ];
        DEPENDENCIES
    }

    fn build(&mut self, _cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn start(&mut self, cx: &mut StartCx<'_>) -> Result<(), RuntimeError> {
        let Some(targets) = self.0.take() else {
            return Ok(());
        };
        cx.world()
            .resource_mut::<UiPanels>()
            .ok_or_else(|| RuntimeError::custom("demo: the UI module is not built"))?
            .add("editor.demo", targets.panel());
        Ok(())
    }
}

/// The scripted session of `--demo`.
fn run_demo(
    platform: &mut Platform,
    window: WindowId,
    editor: Editor,
    out: &Path,
    root: PathBuf,
) -> Result<RunSummary, Box<dyn Error>> {
    let scale = platform.window_info(window)?.scale_factor;
    let log = editor.log.clone();
    let render = RenderConfig::default().with_vsync(false).with_capture(true);
    let targets = demo::Targets::default();
    let mut script = demo::Script::new(window, targets.clone(), scale);
    let resizes = script.resizes();
    let (capture, writer) = capture::capture_module(out, script.shots())?;
    let mut app = app(
        AppConfig::default(),
        &*platform,
        window,
        render,
        editor,
        Some((targets.clone(), capture)),
    )?;
    // The frames read back arrive a frame or two later: a few more frames at the end.
    let frames = demo::script_frames().saturating_add(4);
    tracing::info!(
        target: "pragma-editor.demo",
        "{frames} frames at {} per second into {}",
        capture::FPS,
        out.display()
    );
    let mut project = project::Project::new(&app, root);
    let summary = app.run(
        PlatformRunner::new(platform, window)
            .with_frame_limit(frames)
            .with_input_filter(move |app, input| project.frame(app, input))
            .with_clock(capture::fixed_clock())
            .with_script(move |frame, events| script.frame(frame, events))
            .with_hook(move |platform, _| demo::apply_resize(platform, window, &resizes)),
    )?;
    report(&app);
    let scene = app.world().resource::<scene::SceneEntities>().map(|s| *s);
    drop(app);
    let written = writer
        .join()
        .map_err(|_| "the demo writer panicked")?
        .map_err(|e| format!("the demo writer: {e}"))?;
    println!("pragma-editor demo: {written} frames written");
    let lines: Vec<String> = log
        .snapshot(&LogFilter::all())
        .iter()
        .map(|r| format!("{:>5} {} {}", r.level.name(), r.target, r.message))
        .collect();
    std::fs::write(out.join("log.txt"), lines.join("\n"))?;
    let shots = targets.shots();
    let failures = scene.map_or_else(
        || vec!["the scene was not spawned".to_owned()],
        |scene| demo::check(&shots, scene),
    );
    for (name, facts) in &shots {
        println!("pragma-editor demo: {name}: {facts:?}");
    }
    if written == 0 {
        return Err("no frame was captured".into());
    }
    if !failures.is_empty() {
        return Err(format!(
            "the session failed its checks:\n  {}",
            failures.join("\n  ")
        )
        .into());
    }
    println!("pragma-editor demo: every check of the session passed");
    Ok(summary)
}

/// What the frames did, from the runtime's and the modules' reports.
fn report(app: &App) {
    if let Some(stats) = app.world().resource::<RenderStats>() {
        let counters = stats.last.as_ref().map(|r| r.counters);
        println!(
            "pragma-editor: {} frames presented, {} skipped, {} render warnings; last frame {:?}",
            stats.presented, stats.skipped, stats.warnings, counters
        );
    }
    for fault in app.lifecycle_faults() {
        eprintln!("pragma-editor: fault {fault:?}");
    }
    if let Some(report) = app.report() {
        for fault in &report.faults {
            eprintln!("pragma-editor: fault {fault:?}");
        }
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use std::time::Duration;

    use pragma_engine::pragma_platform::ScriptedPlatform;
    use pragma_engine::pragma_runtime::prelude::{Name, Transform};
    use pragma_engine::pragma_runtime::reflect::TypeRegistry;
    use pragma_engine::renderer::RenderBackend;
    use pragma_engine_editor::RunnerInput;
    use pragma_engine_editor::pragma_editor::EditorResource;
    use pragma_engine_editor::pragma_editor::core::{
        EditorRequest, SelectMode, TRANSFORM, vec3_value,
    };

    use super::*;

    /// Frames of the platform runner (it carries the editor's control events into the next
    /// frame), one fixed step of time each.
    struct Session {
        platform: ScriptedPlatform,
        window: WindowId,
        clock: Duration,
        project: project::Project,
    }

    impl Session {
        fn frames(&mut self, app: &mut App, n: u64) -> Result<(), RuntimeError> {
            let start = self.clock;
            let mut frame = 0_u32;
            PlatformRunner::new(&mut self.platform, self.window)
                .with_frame_limit(n)
                .with_input_filter(|app, input| self.project.frame(app, input))
                .with_clock(move || {
                    frame = frame.saturating_add(1);
                    start + Duration::from_secs(1) * frame / 60
                })
                .run(app)?;
            self.clock += Duration::from_secs(1) * u32::try_from(n).unwrap_or(0) / 60;
            Ok(())
        }
    }

    fn request(app: &mut App, r: EditorRequest) {
        if let Some(e) = app.world_mut().resource_mut::<EditorResource>() {
            e.0.request(r);
        }
    }

    fn steps(app: &App) -> u64 {
        app.world()
            .resource::<PhysicsStats>()
            .map_or(0, |s| s.steps)
    }

    #[test]
    fn the_editor_edits_undoes_and_plays_the_default_scene() -> Result<(), Box<dyn Error>> {
        let mut platform = ScriptedPlatform::new();
        let window = platform.create_window(&WindowConfig::new("pragma-editor"))?;
        let render = RenderConfig::new(RenderBackend::Null {
            width: 640,
            height: 400,
        });
        let config = AppConfig::default().with_workers(2);
        let mut app = app(config, &platform, window, render, editor(), None)?;
        app.start()?;
        let mut s = Session {
            platform,
            window,
            clock: Duration::ZERO,
            project: project::Project::new(&app, std::env::temp_dir()),
        };
        s.frames(&mut app, 3)?;

        // Every component of the scene is in the registry under its stable name.
        let registry = TypeRegistry::from_world(app.world());
        for name in [
            "pragma.Name",
            "pragma.Transform",
            "pragma.RigidBody",
            "pragma.Collider",
        ] {
            assert!(registry.get(name).is_some(), "{name} is not registered");
        }
        let scene = app
            .world()
            .resource::<scene::SceneEntities>()
            .map(|s| *s)
            .ok_or("no scene")?;
        assert_eq!(
            app.world()
                .get::<Name>(pragma_engine_editor::pragma_editor::core::resolve(
                    app.world(),
                    scene.crate_box
                )?)
                .map(Name::as_str),
            Some("Crate")
        );

        // Editing starts paused: nothing steps.
        let before = steps(&app);
        s.frames(&mut app, 5)?;
        assert_eq!(steps(&app), before);

        // Select, edit a field, undo: the transform is back exactly.
        let ball = pragma_engine_editor::pragma_editor::core::resolve(app.world(), scene.ball)?;
        let start = app.world().get::<Transform>(ball).copied();
        request(
            &mut app,
            EditorRequest::Select {
                entity: scene.ball,
                mode: SelectMode::Replace,
            },
        );
        request(
            &mut app,
            EditorRequest::SetField {
                entity: scene.ball,
                component: TRANSFORM.into(),
                path: "translation".into(),
                value: vec3_value(Vec3::new(1.0, 5.0, 1.0)),
            },
        );
        s.frames(&mut app, 2)?;
        let moved = app.world().get::<Transform>(ball).map(|t| t.translation);
        assert_eq!(moved, Some(Vec3::new(1.0, 5.0, 1.0)));
        request(&mut app, EditorRequest::Undo);
        s.frames(&mut app, 2)?;
        assert_eq!(app.world().get::<Transform>(ball).copied(), start);

        // Play: the world steps; step(1) pauses and runs exactly one fixed step.
        request(&mut app, EditorRequest::Play);
        s.frames(&mut app, 10)?;
        assert!(steps(&app) > before + 3, "{}", steps(&app));
        request(&mut app, EditorRequest::Step(1));
        s.frames(&mut app, 3)?;
        let paused = steps(&app);
        s.frames(&mut app, 5)?;
        assert_eq!(steps(&app), paused);

        let selected = app
            .world()
            .resource::<EditorResource>()
            .map(|e| (e.0.selection.primary(), e.0.errors()));
        assert_eq!(selected, Some((Some(scene.ball), 0)));
        assert_eq!(app.report().map(|r| r.totals.faults), Some(0));
        app.stop()?;
        Ok(())
    }

    #[test]
    fn stop_restores_the_scene_and_the_timeline_replays_the_session() -> Result<(), Box<dyn Error>>
    {
        let mut platform = ScriptedPlatform::new();
        let window = platform.create_window(&WindowConfig::new("pragma-editor"))?;
        let render = RenderConfig::new(RenderBackend::Null {
            width: 640,
            height: 400,
        });
        let config = AppConfig::default().with_workers(2);
        let mut app = app(config, &platform, window, render, editor(), None)?;
        app.start()?;
        let mut s = Session {
            platform,
            window,
            clock: Duration::ZERO,
            project: project::Project::new(&app, std::env::temp_dir()),
        };
        s.frames(&mut app, 3)?;
        let scene = app
            .world()
            .resource::<scene::SceneEntities>()
            .map(|s| *s)
            .ok_or("no scene")?;
        let ball = |app: &App| {
            pragma_engine_editor::pragma_editor::core::resolve(app.world(), scene.ball)
                .ok()
                .and_then(|e| app.world().get::<Transform>(e))
                .copied()
        };
        let replay = |app: &App| {
            app.world()
                .resource::<EditorResource>()
                .and_then(|e| e.0.replay().map(|r| (r.len(), r.cursor())))
        };
        let start = ball(&app);
        assert!(start.is_some());
        request(
            &mut app,
            EditorRequest::Select {
                entity: scene.ball,
                mode: SelectMode::Replace,
            },
        );
        s.frames(&mut app, 1)?;
        let before = steps(&app);

        // Play: the balls fall while the runner records every frame.
        request(&mut app, EditorRequest::Play);
        s.frames(&mut app, 20)?;
        assert!(steps(&app) > before + 10, "{}", steps(&app));
        assert_ne!(ball(&app), start);

        // Stop: the world is back at the snapshot and the session is a replay.
        request(&mut app, EditorRequest::Stop);
        s.frames(&mut app, 3)?;
        // The frames from the one after Play to the one Stop applied in (it stepped too).
        assert_eq!(ball(&app), start);
        assert_eq!(
            app.world()
                .resource::<EditorResource>()
                .and_then(|e| e.0.selection.primary()),
            Some(scene.ball)
        );
        let stopped = steps(&app);
        let played = stopped - before;
        let (len, cursor) = replay(&app).ok_or("no replay")?;
        assert_eq!((len, cursor), (20, 0));

        // The timeline plays the recording: the runner gives the app the recorded frames, and the
        // simulation takes the recorded number of steps.
        request(&mut app, EditorRequest::TimelineSeek(len));
        s.frames(&mut app, u64::try_from(len)? + 4)?;
        assert_eq!(replay(&app), Some((len, len)));
        let replayed = app.world().resource::<RunnerInput>().map(|r| r.replayed());
        assert_eq!(replayed, Some(u64::try_from(len)?));
        // The app's fixed-step accumulator is not part of the runtime's snapshot: the first
        // replayed frame may take one step more or less than it took live.
        let replayed_steps = steps(&app) - stopped;
        assert!(
            replayed_steps.abs_diff(played) <= 1,
            "{replayed_steps} vs {played}"
        );
        // At the end of the recording the clock holds still.
        s.frames(&mut app, 5)?;
        assert_eq!(steps(&app) - stopped, replayed_steps);

        let errors = app
            .world()
            .resource::<EditorResource>()
            .map(|e| e.0.errors());
        assert_eq!(errors, Some(0));
        assert_eq!(app.report().map(|r| r.totals.faults), Some(0));
        app.stop()?;
        Ok(())
    }

    #[test]
    fn dropped_model_round_trips_and_rebuilds() -> Result<(), Box<dyn Error>> {
        use pragma_engine::{
            models::ModelPart,
            pragma_ecs::{Entity, Query},
            pragma_platform::PlatformEvent,
        };
        let root = std::env::temp_dir().join(format!(
            "pragma-import-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir(&root)?;
        let file = root.join("triangle.gltf");
        std::fs::write(
            &file,
            r#"{
              "asset":{"version":"2.0"},
              "buffers":[{"uri":"triangle.bin","byteLength":36}],
              "bufferViews":[{"buffer":0,"byteLength":36}],
              "accessors":[{"bufferView":0,"componentType":5126,"count":3,
                            "type":"VEC3","min":[0,0,0],"max":[1,1,0]}],
              "images":[{"uri":"maps/color.png"}],"textures":[{"source":0}],
              "materials":[{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}],
              "meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0},
                                       {"attributes":{"POSITION":0}}]}],
              "nodes":[{"translation":[2,0,0],"children":[1]},{"mesh":0}],
              "scenes":[{"nodes":[0]}],"scene":0
            }"#,
        )?;
        std::fs::write(
            root.join("triangle.bin"),
            [0f32, 0., 0., 1., 0., 0., 0., 1., 0.]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>(),
        )?;
        // A missing external file must leave the destination available for retry.
        assert!(pragma_engine::assets::copy_model(&root, &file).is_err());
        assert!(!root.join("assets/triangle").exists());
        std::fs::create_dir(root.join("maps"))?;
        let image = root.join("maps/color.png");
        let mut encoder = png::Encoder::new(std::fs::File::create(&image)?, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()?
            .write_image_data(&[255, 0, 0, 255])?;
        let launch = || -> Result<(App, Session), Box<dyn Error>> {
            let mut platform = ScriptedPlatform::new();
            let window = platform.create_window(&WindowConfig::new("pragma-editor"))?;
            let render = RenderConfig::new(RenderBackend::Null {
                width: 640,
                height: 400,
            });
            let config = AppConfig::default().with_workers(2);
            let mut app = app(config, &platform, window, render, editor(), None)?;
            app.start()?;
            let s = Session {
                platform,
                window,
                clock: Duration::ZERO,
                project: project::Project::new(&app, root.clone()),
            };

            Ok((app, s))
        };
        let (mut app, mut s) = launch()?;
        request(&mut app, EditorRequest::NewScene { discard: true });
        s.frames(&mut app, 3)?;
        let mut meshes = Query::<(Entity, &ModelPart, &Mesh3d)>::new()?;
        s.platform.push_event(PlatformEvent::FileDropped {
            window: s.window,
            path: file.clone(),
        });
        for _ in 0..100 {
            s.frames(&mut app, 2)?;
            if meshes.iter(app.world())?.count() == 2 {
                break;
            }
        }
        assert_eq!(meshes.iter(app.world())?.count(), 2);
        assert!(root.join("assets/triangle/triangle.bin").exists());
        for (entity, part, _) in meshes.iter(app.world())? {
            assert_eq!(part.source, "/assets/triangle/triangle.gltf");
            let parent = app
                .world()
                .get::<Parent>(entity)
                .ok_or("missing mesh node")?
                .get();
            let root_node = app
                .world()
                .get::<Parent>(parent)
                .ok_or("missing root")?
                .get();
            assert_eq!(
                app.world()
                    .get::<Transform>(root_node)
                    .ok_or("missing pose")?
                    .translation,
                Vec3::new(2., 0., 0.)
            );
        }
        request(
            &mut app,
            EditorRequest::Instantiate {
                scene: scene::cube_template(),
                parent: None,
            },
        );
        s.frames(&mut app, 3)?;
        let id = Query::<&pragma_engine_editor::pragma_editor::core::SceneId>::new()?
            .iter(app.world())?
            .next()
            .copied()
            .ok_or("missing id")?;
        request(
            &mut app,
            EditorRequest::SetField {
                entity: id,
                component: TRANSFORM.into(),
                path: "translation".into(),
                value: vec3_value(Vec3::new(4., 5., 6.)),
            },
        );
        s.frames(&mut app, 2)?;
        let saved = root.join("saved.scene");
        request(&mut app, EditorRequest::SaveSceneAs(saved.clone()));
        s.frames(&mut app, 2)?;
        let text = std::fs::read_to_string(&saved)?;
        assert!(
            text.contains("pragma.ModelPart")
                && text.contains("pragma.Primitive")
                && !text.contains("Mesh3d")
        );
        app.stop()?;
        drop((app, s));
        let (mut app, mut s) = launch()?;
        s.frames(&mut app, 3)?;
        request(
            &mut app,
            EditorRequest::OpenScene {
                path: saved,
                discard: true,
            },
        );
        let mut meshes = Query::<(Entity, &ModelPart, &Mesh3d)>::new()?;
        for _ in 0..100 {
            s.frames(&mut app, 2)?;
            if meshes.iter(app.world())?.count() == 2 {
                break;
            }
        }
        assert_eq!(meshes.iter(app.world())?.count(), 2);
        let mut all = Query::<&Mesh3d>::new()?;
        let count = all.iter(app.world())?.count();
        assert_eq!(count, 3);
        for stage in ["opened", "stopped"] {
            if stage == "stopped" {
                request(&mut app, EditorRequest::Play);
                s.frames(&mut app, 10)?;
                assert!(steps(&app) > 0);
                request(&mut app, EditorRequest::Pause);
                s.frames(&mut app, 3)?;
                for _ in 0..10 {
                    let before = steps(&app);
                    request(&mut app, EditorRequest::Step(1));
                    s.frames(&mut app, 3)?;
                    assert_eq!(steps(&app), before + 1);
                }
                request(&mut app, EditorRequest::Stop);
                s.frames(&mut app, 5)?;
            }
            let edited = pragma_engine_editor::pragma_editor::core::resolve(app.world(), id)?;
            assert_eq!(
                app.world().get::<Transform>(edited).map(|t| t.translation),
                Some(Vec3::new(4., 5., 6.))
            );
            let mut parts = meshes.iter(app.world())?;
            let first = parts.next().ok_or("missing textured pair")?.2.material;
            assert_ne!(first, parts.next().ok_or("missing second part")?.2.material);
            let path = root.join(format!("{stage}.scene"));
            request(&mut app, EditorRequest::SaveSceneAs(path.clone()));
            s.frames(&mut app, 2)?;
            assert_eq!(std::fs::read_to_string(path)?, text);
            assert_eq!(meshes.iter(app.world())?.count(), 2);
        }
        request(
            &mut app,
            EditorRequest::Instantiate {
                scene: scene::cube_template(),
                parent: None,
            },
        );
        s.frames(&mut app, 3)?;
        assert_eq!(all.iter(app.world())?.count(), count + 1);
        request(&mut app, EditorRequest::Undo);
        s.frames(&mut app, 3)?;
        assert_eq!(all.iter(app.world())?.count(), count);
        request(&mut app, EditorRequest::Redo);
        s.frames(&mut app, 3)?;
        assert_eq!(all.iter(app.world())?.count(), count + 1);
        // The untextured sibling stays visible when just the map disappears.
        for (original, model, visible) in [
            (&image, root.join("assets/triangle/maps/color.png"), 1),
            (&file, root.join("assets/triangle/triangle.gltf"), 0),
        ] {
            std::fs::remove_file(&model)?;
            for expected in [visible, 2] {
                if expected == 2 {
                    std::fs::copy(original, &model)?;
                }
                let deadline = std::time::Instant::now() + Duration::from_secs(5);
                while meshes.iter(app.world())?.count() != expected
                    && std::time::Instant::now() < deadline
                {
                    s.frames(&mut app, 2)?;
                }
                assert_eq!(meshes.iter(app.world())?.count(), expected);
            }
        }
        request(&mut app, EditorRequest::Import(file));
        s.frames(&mut app, 2)?;
        request(&mut app, EditorRequest::NewScene { discard: true });
        s.frames(&mut app, 10)?;
        assert_eq!(Query::<&ModelPart>::new()?.iter(app.world())?.count(), 0);
        assert!(root.join("assets/triangle-1/triangle.gltf").exists());
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
