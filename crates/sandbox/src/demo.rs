//! `--demo DIR`: a scripted session on a real window, captured to PNG files (stage E2's visual
//! result).
//!
//! The script drives the sandbox the way a person would: pointer events that enter each frame
//! after the platform's own (`PlatformRunner::with_script`), a real resize of the window
//! (`request_inner_size`) and a change of the scale factor (a `ScaleFactorChanged` event, as a
//! move to a display with another DPI sends). Time is a fixed 1/30 s per frame, so the session
//! is the same on every machine. Every frame is read back from the renderer's capture mirror of
//! the window (`RenderConfig::with_capture`) with the pointer drawn in, and written to
//! `DIR/video/NNNN.png` on a fixed canvas (the window's first size); a few frames are also
//! written to `DIR/shots/NN_name.png` at the window's size of the moment.

// The script's arithmetic on positions and frame counts, and the PNG writer's on its own
// buffers (sized here).
#![allow(clippy::arithmetic_side_effects)]

use std::cell::Cell;
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use pragma_engine::pragma_ecs::{EcsError, Res, ResMut};
use pragma_engine::pragma_platform::{
    ButtonState, LogicalSize, MouseButton as Button, PhysicalPosition, PlatformBackend,
    PlatformEvent, WindowId,
};
use pragma_engine::prelude::*;
use pragma_engine::renderer::CapturedFrame;

use crate::panels::DemoTargets;

/// The frames per second of the session and of the video.
pub const FPS: u32 = 30;

/// One step of the script.
#[derive(Debug, Clone, Copy)]
enum Step {
    /// Nothing happens for this many frames.
    Wait(u64),
    /// The pointer glides to the center of a widget over this many frames.
    Move(&'static str, u64),
    /// The primary button goes down, and up in the next frame.
    Click,
    /// Press at a fraction of a widget's width, drag to another over the frames, release.
    Drag(&'static str, f32, f32, u64),
    /// This frame is also saved as `shots/NN_name.png`.
    Shot(&'static str),
    /// The window is asked for this inner size in logical pixels.
    Resize(f64, f64),
    /// The scale factor changes, as on a move to another display.
    Scale(f64),
}

/// The session: about nine and a half seconds at 30 frames per second.
const SCRIPT: &[Step] = &[
    Step::Wait(15),
    Step::Shot("panels"),
    // Pause, then three single steps.
    Step::Move("pause", 14),
    Step::Click,
    Step::Wait(5),
    Step::Shot("paused"),
    Step::Move("step", 8),
    Step::Click,
    Step::Wait(4),
    Step::Click,
    Step::Wait(4),
    Step::Click,
    Step::Wait(5),
    Step::Shot("stepped"),
    // The debug layers: colliders and the grid off, then on again.
    Step::Move("colliders", 10),
    Step::Click,
    Step::Wait(4),
    Step::Move("grid", 8),
    Step::Click,
    Step::Wait(6),
    Step::Shot("layers_off"),
    Step::Move("colliders", 8),
    Step::Click,
    Step::Wait(2),
    Step::Move("grid", 8),
    Step::Click,
    Step::Wait(2),
    // A new scene in slow motion: reset, play, a quarter of the time scale.
    Step::Move("reset", 10),
    Step::Click,
    Step::Wait(2),
    Step::Move("x0.25", 10),
    Step::Click,
    Step::Wait(2),
    Step::Move("pause", 10),
    Step::Click,
    Step::Wait(15),
    Step::Shot("slow_motion"),
    // The time scale by its slider: back up to about 1.
    Step::Move("scale", 8),
    Step::Drag("scale", 0.3, 0.62, 14),
    Step::Wait(7),
    Step::Shot("time_scale"),
    // A smaller window, then 150 % DPI, then back.
    Step::Resize(1024.0, 600.0),
    Step::Wait(12),
    Step::Shot("resized"),
    Step::Scale(1.5),
    Step::Wait(7),
    Step::Move("x2", 12),
    Step::Click,
    Step::Wait(10),
    Step::Shot("dpi_150"),
    Step::Scale(1.0),
    Step::Resize(1280.0, 720.0),
    Step::Wait(12),
    Step::Shot("restored"),
    Step::Wait(5),
];

/// The frames the script takes.
pub fn script_frames() -> u64 {
    SCRIPT
        .iter()
        .map(|step| match *step {
            Step::Wait(n) | Step::Move(_, n) => n,
            Step::Drag(_, _, _, n) => n + 2,
            Step::Click => 2,
            Step::Shot(_) => 1,
            Step::Resize(..) | Step::Scale(_) => 0,
        })
        .sum()
}

/// The script's state between frames.
#[derive(Debug)]
pub struct Script {
    window: WindowId,
    targets: DemoTargets,
    step: usize,
    /// Frames spent in the current step.
    elapsed: u64,
    /// The pointer in physical pixels, and where the current glide started.
    pointer: (f64, f64),
    from: (f64, f64),
    scale: f64,
    /// A resize for the platform hook.
    resize: Rc<Cell<Option<LogicalSize>>>,
    /// Shot names by frame index (shared with the capture module).
    shots: Arc<Mutex<BTreeMap<u64, String>>>,
    taken: usize,
}

impl Script {
    /// The script for `window`, aiming at the panels' `targets`.
    pub fn new(window: WindowId, targets: DemoTargets, scale: f64) -> Self {
        Self {
            window,
            targets,
            step: 0,
            elapsed: 0,
            pointer: (640.0 * scale, 420.0 * scale),
            from: (640.0 * scale, 420.0 * scale),
            scale,
            resize: Rc::new(Cell::new(None)),
            shots: Arc::default(),
            taken: 0,
        }
    }

    /// The resize requests for the platform hook.
    pub fn resizes(&self) -> Rc<Cell<Option<LogicalSize>>> {
        Rc::clone(&self.resize)
    }

    /// The shot names by frame index.
    pub fn shots(&self) -> Arc<Mutex<BTreeMap<u64, String>>> {
        Arc::clone(&self.shots)
    }

    /// The physical position of a point of a widget, `fx` of the way across.
    fn at(&self, name: &str, fx: f32) -> Option<(f64, f64)> {
        let rect = self.targets.rect(name)?;
        let x = rect.min.x + (rect.max.x - rect.min.x) * fx;
        let y = (rect.min.y + rect.max.y) * 0.5;
        Some((f64::from(x) * self.scale, f64::from(y) * self.scale))
    }

    fn moved(&mut self, to: (f64, f64), out: &mut Vec<PlatformEvent>) {
        self.pointer = to;
        out.push(PlatformEvent::CursorMoved {
            window: self.window,
            position: PhysicalPosition { x: to.0, y: to.1 },
        });
    }

    fn button(&self, state: ButtonState, out: &mut Vec<PlatformEvent>) {
        out.push(PlatformEvent::MouseButton {
            window: self.window,
            button: Button::Left,
            state,
        });
    }

    /// The events of frame `frame`.
    pub fn frame(&mut self, frame: u64, out: &mut Vec<PlatformEvent>) {
        // Instant steps run until a step takes frames.
        while let Some(&step) = SCRIPT.get(self.step) {
            let done = self.run(step, frame, out);
            if done {
                self.step += 1;
                self.elapsed = 0;
                self.from = self.pointer;
            } else {
                self.elapsed += 1;
                return;
            }
            // A shot is this frame as it is: later steps wait for the next frame.
            if matches!(
                step,
                Step::Wait(_) | Step::Move(..) | Step::Click | Step::Drag(..) | Step::Shot(_)
            ) {
                return;
            }
        }
    }

    /// Runs `step` for this frame; whether it is finished.
    fn run(&mut self, step: Step, frame: u64, out: &mut Vec<PlatformEvent>) -> bool {
        let t = self.elapsed;
        match step {
            Step::Wait(n) => t + 1 >= n,
            Step::Move(name, n) => {
                if let Some(to) = self.at(name, 0.5) {
                    let k = (t + 1) as f64 / n.max(1) as f64;
                    // Ease in and out.
                    let k = k * k * (3.0 - 2.0 * k);
                    let p = (
                        self.from.0 + (to.0 - self.from.0) * k,
                        self.from.1 + (to.1 - self.from.1) * k,
                    );
                    self.moved(p, out);
                }
                t + 1 >= n
            }
            Step::Click => {
                let state = if t == 0 {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                self.button(state, out);
                t >= 1
            }
            Step::Drag(name, a, b, n) => {
                if t == 0 {
                    if let Some(p) = self.at(name, a) {
                        self.moved(p, out);
                    }
                    self.button(ButtonState::Pressed, out);
                } else if t <= n {
                    let k = t as f32 / n.max(1) as f32;
                    if let Some(p) = self.at(name, a + (b - a) * k) {
                        self.moved(p, out);
                    }
                } else {
                    self.button(ButtonState::Released, out);
                }
                t > n
            }
            Step::Shot(name) => {
                self.taken += 1;
                self.shots
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(frame, format!("{:02}_{name}", self.taken));
                println!("sandbox demo: shot '{name}' at frame {frame}");
                true
            }
            Step::Resize(width, height) => {
                self.resize.set(Some(LogicalSize { width, height }));
                println!("sandbox demo: window resized to {width}×{height}");
                true
            }
            Step::Scale(scale) => {
                // The pointer stays on the screen: its physical position is kept.
                self.scale = scale;
                out.push(PlatformEvent::ScaleFactorChanged {
                    window: self.window,
                    scale_factor: scale,
                });
                println!("sandbox demo: scale factor {scale}");
                true
            }
        }
    }
}

/// Applies the script's resize requests to the window (the runner's hook, before the pump).
pub fn apply_resize<P: PlatformBackend>(
    platform: &mut P,
    window: WindowId,
    resize: &Cell<Option<LogicalSize>>,
) {
    if let Some(size) = resize.take()
        && let Err(error) = platform.request_inner_size(window, size)
    {
        eprintln!("sandbox demo: resize: {error}");
    }
}

// -------------------------------------------------------------------------------------------
// Captures.

/// A frame for the writer.
struct Shot {
    frame: CapturedFrame,
    pointer: Option<(f64, f64)>,
    name: Option<String>,
}

/// The demo's module: requests a capture every frame and hands what comes back to the writer.
#[derive(Debug)]
pub struct CaptureModule {
    state: Option<CaptureState>,
}

/// The capture module's world resource.
struct CaptureState {
    writer: SyncSender<Shot>,
    shots: Arc<Mutex<BTreeMap<u64, String>>>,
    /// Frames requested so far: the next frame's index.
    index: u64,
    /// The index and the pointer of each requested runtime frame.
    requested: BTreeMap<u64, (u64, Option<(f64, f64)>)>,
    /// The render warnings already printed.
    warned: u64,
}

impl std::fmt::Debug for CaptureState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptureState")
            .field("index", &self.index)
            .finish_non_exhaustive()
    }
}

impl CaptureModule {
    /// The module, sending frames to `writer`, named by `shots`.
    fn new(writer: SyncSender<Shot>, shots: Arc<Mutex<BTreeMap<u64, String>>>) -> Self {
        Self {
            state: Some(CaptureState {
                writer,
                shots,
                index: 0,
                requested: BTreeMap::new(),
                warned: 0,
            }),
        }
    }
}

impl Module for CaptureModule {
    fn name(&self) -> &'static str {
        "sandbox.demo"
    }

    fn dependencies(&self) -> &[Dependency] {
        const DEPENDENCIES: &[Dependency] = &[
            Dependency::required(pragma_engine::renderer::NAME),
            Dependency::required(pragma_engine::input::NAME),
        ];
        DEPENDENCIES
    }

    fn build(&mut self, cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        if let Some(state) = self.state.take() {
            cx.world().insert_resource(state);
        }
        cx.add_system(Phase::PostUpdate, "capture", capture)?;
        Ok(())
    }

    fn stop(&mut self, cx: &mut StopCx<'_>) -> Result<(), RuntimeError> {
        // The writer ends when its last sender is gone.
        drop(cx.world().remove_resource::<CaptureState>());
        Ok(())
    }
}

fn capture(
    (time, input, stats): (Res<FrameTime>, Res<Input>, Res<RenderStats>),
    mut screen: ResMut<ScreenCapture>,
    mut state: ResMut<CaptureState>,
) -> Result<(), EcsError> {
    let state = &mut *state;
    if let Some(report) = &stats.last
        && !report.warnings.is_empty()
        && state.warned != stats.warnings
    {
        state.warned = stats.warnings;
        println!(
            "sandbox demo: render warnings of frame {}: {:?}",
            report.frame, report.warnings
        );
    }
    screen.request();
    let pointer = input.mouse().cursor().map(|c| (c.x, c.y));
    state
        .requested
        .insert(time.frame.get(), (state.index, pointer));
    state.index += 1;
    while let Some(frame) = screen.take() {
        let Some((index, pointer)) = state.requested.remove(&frame.frame) else {
            continue;
        };
        let name = state
            .shots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&index)
            .cloned();
        // The writer is slower than a frame at times: the session waits (its clock is fixed).
        if state
            .writer
            .send(Shot {
                frame,
                pointer,
                name,
            })
            .is_err()
        {
            eprintln!("sandbox demo: the writer stopped");
        }
    }
    // Requests the renderer never answered (skipped frames) are forgotten.
    let oldest = time.frame.get().saturating_sub(16);
    state.requested.retain(|&frame, _| frame >= oldest);
    Ok(())
}

/// The writer thread: the number of frames written, or what went wrong.
pub type Writer = JoinHandle<Result<u64, String>>;

/// The capture module and the writer thread writing into `out`.
pub fn capture_module(
    out: &Path,
    shots: Arc<Mutex<BTreeMap<u64, String>>>,
) -> Result<(CaptureModule, Writer), Box<dyn Error>> {
    std::fs::create_dir_all(out.join("video"))?;
    std::fs::create_dir_all(out.join("shots"))?;
    let (sender, receiver) = sync_channel::<Shot>(8);
    let out = out.to_path_buf();
    let writer = std::thread::Builder::new()
        .name("sandbox-demo-writer".to_owned())
        .spawn(move || write_frames(&out, &receiver))?;
    Ok((CaptureModule::new(sender, shots), writer))
}

/// The writer thread: every frame onto the video canvas, named frames as shots.
fn write_frames(out: &Path, frames: &Receiver<Shot>) -> Result<u64, String> {
    let mut canvas: Option<(u32, u32)> = None;
    let mut written = 0_u64;
    let mut next = 0_u64;
    while let Ok(shot) = frames.recv() {
        let Shot {
            frame,
            pointer,
            name,
        } = shot;
        let (width, height) = (frame.width, frame.height);
        if frame.rgba.len() != width as usize * height as usize * 4 || width == 0 || height == 0 {
            continue;
        }
        let mut image = frame.rgba;
        if let Some((x, y)) = pointer {
            draw_cursor(&mut image, width, height, x, y);
        }
        if let Some(name) = name {
            save(
                &out.join("shots").join(format!("{name}.png")),
                &image,
                width,
                height,
            )?;
        }
        let (cw, ch) = *canvas.get_or_insert((width, height));
        let video = place(&image, width, height, cw, ch);
        // The video's frames are numbered without gaps (ffmpeg reads a sequence).
        save(
            &out.join("video").join(format!("{next:04}.png")),
            &video,
            cw,
            ch,
        )?;
        next += 1;
        written += 1;
    }
    Ok(written)
}

/// The image at the top-left of a `cw × ch` canvas (cropped when larger).
fn place(image: &[u8], width: u32, height: u32, cw: u32, ch: u32) -> Vec<u8> {
    let background = [0x20, 0x22, 0x28, 0xff];
    let mut canvas: Vec<u8> = background
        .iter()
        .copied()
        .cycle()
        .take(cw as usize * ch as usize * 4)
        .collect();
    let w = width.min(cw) as usize * 4;
    for y in 0..height.min(ch) as usize {
        let src = y * width as usize * 4;
        let dst = y * cw as usize * 4;
        if let (Some(from), Some(to)) = (image.get(src..src + w), canvas.get_mut(dst..dst + w)) {
            to.copy_from_slice(from);
        }
    }
    canvas
}

/// An arrow pointer: `B` black, `W` white.
const CURSOR: [&str; 19] = [
    "B...........",
    "BB..........",
    "BWB.........",
    "BWWB........",
    "BWWWB.......",
    "BWWWWB......",
    "BWWWWWB.....",
    "BWWWWWWB....",
    "BWWWWWWWB...",
    "BWWWWWWWWB..",
    "BWWWWWWWWWB.",
    "BWWWWWWBBBBB",
    "BWWWBWWB....",
    "BWWBBWWB....",
    "BWB..BWWB...",
    "BB...BWWB...",
    "B.....BWWB..",
    "......BWWB..",
    ".......BB...",
];

fn draw_cursor(image: &mut [u8], width: u32, height: u32, x: f64, y: f64) {
    let (x0, y0) = (x.round() as i64, y.round() as i64);
    for (dy, row) in CURSOR.iter().enumerate() {
        for (dx, c) in row.chars().enumerate() {
            let color = match c {
                'B' => [0, 0, 0],
                'W' => [255, 255, 255],
                _ => continue,
            };
            let (px, py) = (x0 + dx as i64, y0 + dy as i64);
            if px < 0 || py < 0 || px >= i64::from(width) || py >= i64::from(height) {
                continue;
            }
            let i = (py as usize * width as usize + px as usize) * 4;
            if let Some(pixel) = image.get_mut(i..i + 3) {
                pixel.copy_from_slice(&color);
            }
        }
    }
}

fn save(path: &PathBuf, rgba: &[u8], width: u32, height: u32) -> Result<(), String> {
    let error = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = File::create(path).map_err(|e| error(&e))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|e| error(&e))?;
    writer.write_image_data(rgba).map_err(|e| error(&e))?;
    writer.finish().map_err(|e| error(&e))
}

/// A clock of exactly one frame per call: 1/30 s.
pub fn fixed_clock() -> impl FnMut() -> Duration {
    let mut frames = 0_u32;
    move || {
        frames = frames.saturating_add(1);
        Duration::from_secs(1) * frames / FPS
    }
}
