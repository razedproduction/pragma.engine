//! What needs the module's inside: a device lost at will, and one that does not come back.

use std::sync::{Arc, PoisonError};
use std::time::Duration;

use pragma_engine_core::pragma_platform::{
    PhysicalSize, PlatformBackend, PlatformEvent, ScriptedPlatform, WindowConfig,
};
use pragma_engine_core::pragma_runtime::prelude::*;
use pragma_engine_core::pragma_runtime::transform::{Transform, TransformModule};
use pragma_engine_core::{MainWindow, pragma_math::Vec3};
use pragma_renderer::core::{FrameOutcome, LinearRgba, MaterialDesc, MeshData};
use pragma_renderer::pragma_rhi::InstanceDescriptor;

use super::*;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const SIZE: (u32, u32) = (64, 48);

struct Fixture {
    app: App,
    gpu: Slot,
    input: FrameInput,
}

impl Fixture {
    fn new(window: Option<MainWindow>) -> Result<Self> {
        let config = RenderConfig::new(RenderBackend::Null {
            width: SIZE.0,
            height: SIZE.1,
        })
        .with_capture(true);
        let module = RenderModule::new(config);
        let gpu = Arc::clone(&module.gpu);
        let mut app = App::builder(AppConfig::default().with_workers(2))?
            .module(TransformModule::default())?
            .module(module)?
            .build()?;
        if let Some(window) = &window {
            app.world_mut().insert_resource(window.clone());
        }
        app.start()?;
        if let (Some(window), Some(state)) =
            (window, app.world_mut().resource_mut::<ExtractState>())
        {
            state.follow(window.id);
        }
        Ok(Self {
            app,
            gpu,
            input: FrameInput::new(),
        })
    }

    /// Runs `n` frames of 100 ms; the events and the control of `input` enter the first.
    fn frames(&mut self, n: u32) -> Result {
        for _ in 0..n {
            self.input.now = self.input.now.saturating_add(Duration::from_millis(100));
            self.app.frame(&mut self.input)?;
            self.input.clear();
        }
        Ok(())
    }

    fn with_gpu<T>(&self, f: impl FnOnce(&mut Gpu) -> T) -> Result<T> {
        let mut slot = self.gpu.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(f(slot.as_mut().ok_or("not started")?))
    }

    fn stats(&self) -> Result<RenderStats> {
        let stats = self.app.world().resource::<RenderStats>();
        Ok(stats.ok_or("no stats")?.clone())
    }

    fn assets(&mut self) -> Result<&mut RenderAssets> {
        let assets = self.app.world_mut().resource_mut::<RenderAssets>();
        Ok(assets.ok_or("no assets")?)
    }

    fn faults(&self) -> u64 {
        self.app.report().map_or(0, |r| r.totals.faults)
    }

    /// A camera and a triangle in front of it.
    fn scene(&mut self) -> Result {
        let commands = self.assets()?.commands();
        let triangle = MeshData::new(vec![Vec3::ZERO, Vec3::X, Vec3::Y], vec![0, 1, 2])?;
        let mesh = commands.add_mesh(triangle);
        let red = LinearRgba::rgb(1.0, 0.0, 0.0);
        let material = commands.add_material(MaterialDesc::lit(red));
        let world = self.app.world_mut();
        world.spawn_bundle((Mesh3d::new(mesh, material), Transform::IDENTITY))?;
        world.spawn_bundle((Camera3d::default(), Transform::from_xyz(0.0, 0.0, 5.0)))?;
        Ok(())
    }

    fn instances(&self) -> Result<u32> {
        let last = self.stats()?.last.ok_or("no report")?;
        Ok(last.counters.instances)
    }
}

#[test]
fn without_vsync_the_window_takes_the_mode_it_has() {
    use PresentMode::{Fifo, FifoRelaxed, Immediate, Mailbox};
    for (supported, mode) in [
        (&[Fifo, Immediate, Mailbox][..], Mailbox),
        (&[Fifo, FifoRelaxed, Immediate], Immediate),
        (&[Fifo, FifoRelaxed], Fifo),
        (&[], Fifo),
    ] {
        assert_eq!(present_mode(false, supported), mode, "{supported:?}");
        assert_eq!(present_mode(true, supported), Fifo);
    }
}

#[test]
fn a_lost_device_is_replaced_within_the_frame() -> Result {
    let mut fx = Fixture::new(None)?;
    fx.scene()?;
    fx.frames(4)?;
    let before = (fx.instances()?, fx.stats()?.presented);
    assert!(before.0 > 0);

    fx.with_gpu(|gpu| gpu.renderer.simulate_device_loss())?;
    if let Some(capture) = fx.app.world_mut().resource_mut::<ScreenCapture>() {
        capture.request();
    }
    fx.frames(4)?;
    let stats = fx.stats()?;
    assert_eq!(stats.recoveries, 1);
    // No frame is missing, the scene is there again without a word from the game, and the
    // capture asked for in the frame of the loss was taken.
    assert_eq!((fx.instances()?, stats.presented), (before.0, before.1 + 4));
    assert_eq!(stats.skipped, 0);
    let captured = fx.app.world().resource::<ScreenCapture>();
    assert_eq!(captured.map(|c| c.captured), Some(1));
    assert_eq!(fx.faults(), 0);
    fx.app.stop()?;
    Ok(())
}

#[test]
fn a_device_that_stays_lost_ends_in_a_typed_error() -> Result {
    let mut fx = Fixture::new(None)?;
    fx.scene()?;
    fx.frames(3)?;
    // From here on there is no adapter: the driver is gone.
    let empty = Instance::new(&InstanceDescriptor {
        backends: Backends::empty(),
        ..InstanceDescriptor::null()
    });
    let instance = fx.with_gpu(|gpu| std::mem::replace(&mut gpu.instance, empty))?;
    fx.with_gpu(|gpu| gpu.renderer.simulate_device_loss())?;
    // The tries take less than 4 seconds; frames without a device are skipped, not faults.
    fx.frames(20)?;
    assert_eq!(fx.faults(), 0);
    fx.frames(30)?;
    let faults = fx.faults();
    assert!(faults > 0);
    let fault = fx.app.report().map(|r| format!("{:?}", r.faults));
    let fault = fault.ok_or("no report")?;
    assert!(fault.contains("gave up after 5 tries"), "{fault}");
    let error = fx.with_gpu(|gpu| gpu.recovery.gave_up())?;
    assert!(
        matches!(
            error,
            Err(RenderModuleError::DeviceLost { attempts: 5, .. })
        ),
        "{error:?}"
    );
    // It stays that way: no more tries, even with a driver again.
    fx.with_gpu(|gpu| gpu.instance = instance)?;
    fx.frames(5)?;
    assert_eq!(fx.faults(), faults + 5);
    assert_eq!(fx.stats()?.recoveries, 0);
    fx.app.stop()?;
    Ok(())
}

#[test]
fn a_driver_that_comes_back_later_is_found() -> Result {
    let mut fx = Fixture::new(None)?;
    fx.scene()?;
    fx.frames(3)?;
    let empty = Instance::new(&InstanceDescriptor {
        backends: Backends::empty(),
        ..InstanceDescriptor::null()
    });
    let instance = fx.with_gpu(|gpu| std::mem::replace(&mut gpu.instance, empty))?;
    fx.with_gpu(|gpu| gpu.renderer.simulate_device_loss())?;
    fx.frames(5)?;
    assert!(fx.with_gpu(|gpu| gpu.recovery.is_lost())?);
    fx.with_gpu(|gpu| gpu.instance = instance)?;
    fx.frames(20)?;
    assert_eq!((fx.stats()?.recoveries, fx.faults()), (1, 0));
    assert!(fx.instances()? > 0);
    fx.app.stop()?;
    Ok(())
}

/// A window of the scripted platform whose surface is the null one.
fn window() -> Result<(MainWindow, WindowEvents)> {
    let mut platform = ScriptedPlatform::new();
    let id = platform.create_window(&WindowConfig::new("test"))?;
    let handles = platform.window_handles(id)?;
    let size = PhysicalSize::new(SIZE.0, SIZE.1);
    Ok((MainWindow { id, handles, size }, WindowEvents(id)))
}

struct WindowEvents(pragma_engine_core::pragma_platform::WindowId);

impl WindowEvents {
    fn resized(&self, width: u32, height: u32) -> PlatformEvent {
        PlatformEvent::Resized {
            window: self.0,
            size: PhysicalSize::new(width, height),
        }
    }
}

#[test]
fn an_outdated_surface_skips_a_frame_and_follows_the_window() -> Result {
    let (main, events) = window()?;
    let mut fx = Fixture::new(Some(main))?;
    fx.scene()?;
    fx.frames(4)?;
    // The window has a new size before its event arrives: the driver finds out first.
    let resize = |fx: &Fixture, w, h| -> Result {
        fx.with_gpu(|gpu| {
            let surface = gpu.renderer.surface_mut(gpu.surface);
            Ok(surface.ok_or("no surface")?.set_null_size(w, h)?)
        })?
    };
    resize(&fx, 100, 80)?;
    fx.frames(1)?;
    let size = |fx: &Fixture| {
        fx.with_gpu(|gpu| {
            let config = gpu.renderer.surface_configuration(gpu.surface);
            config.map(|c| (c.width, c.height))
        })
    };
    assert_eq!(size(&fx)?, Some((100, 80)));
    fx.input.events.send(events.resized(100, 80))?;
    fx.frames(3)?;
    let last = |fx: &Fixture| -> Result<Vec<FrameOutcome>> {
        let report = fx.stats()?.last.ok_or("no report")?;
        Ok(report.surfaces.iter().map(|s| s.outcome).collect())
    };
    // The window and its mirror.
    assert_eq!(last(&fx)?, [FrameOutcome::Presented; 2]);

    // Without a size nothing is drawn, however long; then the window is back.
    let presented = {
        resize(&fx, 0, 0)?;
        fx.input.events.send(events.resized(0, 0))?;
        fx.frames(2)?;
        let presented = fx.stats()?.presented;
        fx.frames(5)?;
        assert_eq!(fx.stats()?.presented, presented);
        presented
    };
    resize(&fx, 120, 90)?;
    fx.input.events.send(events.resized(120, 90))?;
    fx.frames(4)?;
    assert_eq!(size(&fx)?, Some((120, 90)));
    assert_eq!(last(&fx)?, [FrameOutcome::Presented; 2]);
    assert!(fx.stats()?.presented > presented);
    assert_eq!(fx.faults(), 0);
    fx.app.stop()?;
    Ok(())
}

#[test]
fn what_a_suspended_app_records_is_drawn_after_the_restore() -> Result {
    let mut fx = Fixture::new(None)?;
    fx.frames(2)?;
    fx.input.control.push(ControlEvent::Suspend);
    fx.frames(1)?;
    // An import that ends while the window is minimized.
    fx.scene()?;
    fx.frames(5)?;
    fx.input.control.push(ControlEvent::Resume);
    fx.frames(4)?;
    assert!(fx.instances()? > 0);
    assert_eq!((fx.stats()?.warnings, fx.faults()), (0, 0));
    fx.app.stop()?;
    Ok(())
}
