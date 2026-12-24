//! Stage E0: a platform window cleared through `pragma_rhi` every frame.
//!
//! ```text
//! cargo run -p pragma_engine --example clear
//! cargo run -p pragma_engine --example clear -- --frames 120
//! ```
//!
//! The window is cleared to a color that slowly cycles, so a frozen frame is visible at once.
//! Resize reconfigures the surface, at the size the driver tells where it does; minimize (and an occluded window) skips frames without
//! busy-looping; a DPI change arrives as a resize; closing the window quits cleanly. `--frames N`
//! quits after N frames (CI runs it under Xvfb and headless Wayland that way). Errors of either
//! component end the example with a message and a non-zero status, never a panic.

use std::error::Error;
use std::process::ExitCode;
use std::time::Duration;

use pragma_platform::prelude::*;
use pragma_platform::{Platform, PlatformConfig};
use pragma_rhi::{
    Backends, Color, CommandEncoder, Device, DeviceDescriptor, Instance, InstanceDescriptor,
    Provider, RenderPassColorAttachment, RenderPassDescriptor, RhiError, Surface,
    SurfaceConfiguration, SurfaceError,
};

fn main() -> ExitCode {
    match run() {
        Ok(frames) => {
            println!("clear: {frames} frames presented, closed cleanly");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("clear: {err}");
            ExitCode::FAILURE
        }
    }
}

/// The surface's size follows the window; zero (minimized) means "do not render".
struct Target {
    surface: Surface,
    config: SurfaceConfiguration,
    visible: bool,
}

impl Target {
    fn resize(&mut self, device: &mut Device, size: PhysicalSize) -> Result<(), RhiError> {
        self.visible = !size.is_empty();
        if self.visible && (size.width, size.height) != (self.config.width, self.config.height) {
            self.config.width = size.width;
            self.config.height = size.height;
            self.configure(device)?;
        }
        Ok(())
    }

    /// Configures the surface: every frame is `Outdated` until its size is the window's, which the
    /// driver may know before the window's event arrives. Where it does not tell (Wayland), the
    /// event's size counts.
    fn configure(&mut self, device: &mut Device) -> Result<(), RhiError> {
        match device.surface_capabilities(&self.surface).current_size {
            // Minimized: no swapchain fits it. The next frame looks again.
            Some((0, _) | (_, 0)) => return Ok(()),
            Some((width, height)) => (self.config.width, self.config.height) = (width, height),
            None => {}
        }
        device.configure_surface(&mut self.surface, &self.config)
    }
}

fn run() -> Result<u64, Box<dyn Error>> {
    let max_frames = frames_argument();

    let mut platform =
        Platform::new(&PlatformConfig::default().with_app_id("pragma-engine-clear"))?;
    let window = platform.create_window(&WindowConfig::new("pragma.engine: clear"))?;
    let size = platform.window_info(window)?.inner_size;

    let desc = InstanceDescriptor {
        backends: Backends::VULKAN,
        ..InstanceDescriptor::default()
    };
    let instance = Instance::try_new(&desc, Provider::Native)?;
    let surface = instance.create_surface(platform.window_handles(window)?)?;
    // The first adapter that can present to the window.
    let adapter = instance
        .try_adapters()?
        .into_iter()
        .find(|adapter| adapter.surface_capabilities(&surface).is_supported())
        .ok_or("no GPU adapter can present to the window")?;
    println!(
        "clear: {:?} {}",
        adapter.info().backend,
        adapter.info().name
    );
    // What the adapter has: the default limits are above those of small Vulkan devices.
    let mut device = adapter.request_device(&DeviceDescriptor {
        required_limits: *adapter.limits(),
        ..DeviceDescriptor::default()
    })?;
    let caps = device.surface_capabilities(&surface);
    let format = *caps
        .formats
        .first()
        .ok_or("the surface reports no formats")?;
    let mut target = Target {
        surface,
        config: SurfaceConfiguration {
            format,
            ..SurfaceConfiguration::default()
        },
        visible: false,
    };
    target.resize(&mut device, size)?;

    let mut presented = 0_u64;
    let mut frame = 0_u64;
    loop {
        // A visible window polls; a hidden one sleeps in the platform until something happens.
        let timeout = if target.visible {
            Duration::ZERO
        } else {
            Duration::from_millis(100)
        };
        for event in platform.pump(timeout)?.iter() {
            match *event {
                PlatformEvent::CloseRequested { window: id } if id == window => {
                    platform.close_window(window)?;
                    return Ok(presented);
                }
                PlatformEvent::Resized { window: id, size } if id == window => {
                    target.resize(&mut device, size)?;
                }
                PlatformEvent::Minimized { window: id } if id == window => target.visible = false,
                PlatformEvent::Restored { window: id } if id == window => {
                    let size = platform.window_info(window)?.inner_size;
                    target.resize(&mut device, size)?;
                }
                _ => {}
            }
        }
        if target.visible && draw(&mut device, &mut target, frame)? {
            presented = presented.saturating_add(1);
        }
        frame = frame.saturating_add(1);
        if max_frames.is_some_and(|max| frame >= max) {
            platform.close_window(window)?;
            return Ok(presented);
        }
    }
}

/// Clears and presents one frame; `false` when the frame was skipped.
fn draw(device: &mut Device, target: &mut Target, frame: u64) -> Result<bool, RhiError> {
    device.begin_frame()?;
    let acquired = match device.acquire_frame(&mut target.surface) {
        Ok(acquired) => acquired,
        Err(RhiError::Surface(SurfaceError::Outdated | SurfaceError::Lost)) => {
            target.configure(device)?;
            device.end_frame()?;
            return Ok(false);
        }
        Err(RhiError::Surface(SurfaceError::Timeout | SurfaceError::Occluded)) => {
            device.end_frame()?;
            return Ok(false);
        }
        Err(other) => return Err(other),
    };
    let mut encoder = CommandEncoder::new(Some("clear"));
    encoder
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("clear"),
            color_attachments: &[Some(RenderPassColorAttachment::clear(
                acquired.view,
                color(frame),
            ))],
            depth_stencil_attachment: None,
        })
        .end();
    device.submit([encoder.finish()])?;
    device.present(&mut target.surface)?;
    device.end_frame()?;
    Ok(true)
}

/// A slow cycle through hues, one turn every 600 frames.
fn color(frame: u64) -> Color {
    let turn = (frame % 600) as f64 / 600.0 * std::f64::consts::TAU;
    let channel = |phase: f64| 0.35 + 0.25 * (turn + phase).sin();
    Color::new(
        channel(0.0),
        channel(std::f64::consts::TAU / 3.0),
        channel(2.0 * std::f64::consts::TAU / 3.0),
        1.0,
    )
}

fn frames_argument() -> Option<u64> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--frames" {
            return args.next().and_then(|n| n.parse().ok());
        }
    }
    None
}
