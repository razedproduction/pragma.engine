//! Captures of `--demo`: every frame read back from the renderer's capture mirror of the window,
//! the pointer drawn in, written as PNG by a writer thread (the sandbox's, DECISIONS.md #23).

// The PNG writer's arithmetic on its own buffers (sized here).
#![allow(clippy::arithmetic_side_effects)]

use std::collections::BTreeMap;
use std::error::Error;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use pragma_engine::pragma_ecs::{EcsError, Res, ResMut};
use pragma_engine::prelude::*;
use pragma_engine::renderer::CapturedFrame;

/// The frames per second of the session and of the video.
pub const FPS: u32 = 30;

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
        "pragma-editor.demo.capture"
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
            "pragma-editor demo: render warnings of frame {}: {:?}",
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
            eprintln!("pragma-editor demo: the writer stopped");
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
        .name("pragma-editor-demo-writer".to_owned())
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
