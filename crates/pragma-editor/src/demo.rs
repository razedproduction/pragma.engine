//! `--demo DIR`: a scripted editing session on a real window, captured to PNG files (stage E3's
//! visual result, DECISIONS.md #27).
//!
//! The script drives the editor the way a person would, with pointer events that enter each
//! frame after the platform's own (`PlatformRunner::with_script`) and a real resize of the
//! window: it picks the crate in the viewport (the renderer's pick, the selection's outline),
//! selects a ball in the hierarchy, drags it with the translate gizmo, turns it with the rotate
//! gizmo, edits its position in the inspector, undoes the three edits and redoes one, plays the
//! simulation, pauses it and steps it, moves a dock tab into another dock and resizes the
//! window. The places it aims at come from the editor's last UI frame ([`Targets`], recorded by
//! a UI panel after the editor's). Time is a fixed 1/30 s per frame. Every frame goes to
//! `DIR/video/NNNN.png`, the key frames to `DIR/shots/NN_name.png`, the log panel's records to
//! `DIR/log.txt`; [`Facts`] taken at each shot let `main` check the session.

// The script's arithmetic on positions and frame counts.
#![allow(clippy::arithmetic_side_effects)]

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use pragma_engine::pragma_ecs::World;
use pragma_engine::pragma_math::{Quat, Vec3};
use pragma_engine::pragma_platform::{
    ButtonState, LogicalSize, MouseButton as Button, PhysicalPosition, PlatformBackend,
    PlatformEvent, WindowId,
};
use pragma_engine::pragma_runtime::prelude::Transform;
use pragma_engine::prelude::*;
use pragma_engine::ui::pragma_ui::core::geometry::Rect;
use pragma_engine::ui::pragma_ui::prelude::{Im, Ui};
use pragma_engine::ui::pragma_ui::widgets::dock::DockNode;
use pragma_engine_editor::pragma_editor::core::{SceneId, resolve};
use pragma_engine_editor::pragma_editor::panels::{hierarchy_rows, tabs};
use pragma_engine_editor::pragma_editor::{Editor, EditorResource};

use crate::scene::SceneEntities;

/// What the script knows about the editor's last UI frame: points in logical pixels by name,
/// and the facts of the session.
#[derive(Debug, Default)]
pub struct Inner {
    points: BTreeMap<&'static str, (f32, f32)>,
    /// How far along the current drag is, `0..=1`; 0 when no drag is going on.
    progress: f32,
    /// The gizmo's origin and world size when the drag started.
    anchor: Option<(Vec3, f32)>,
    facts: Facts,
    /// The facts at each shot, by the shot's name.
    pub shots: Vec<(String, Facts)>,
}

/// The editor's state as the session checks it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    /// The primary selected entity.
    pub selected: Option<SceneId>,
    /// Undo steps.
    pub undo: usize,
    /// Redo steps.
    pub redo: usize,
    /// The ball's transform.
    pub ball: Option<Transform>,
    /// Physics steps so far.
    pub steps: u64,
    /// The scene view's size in pixels.
    pub viewport: (u32, u32),
    /// The tabs of the dock that holds the hierarchy.
    pub hierarchy_dock_tabs: usize,
    /// Records in the editor's log.
    pub log: usize,
    /// Requests that failed.
    pub errors: u64,
}

/// The script's targets, shared between the UI panel that records them and the script.
#[derive(Debug, Clone, Default)]
pub struct Targets(Arc<Mutex<Inner>>);

impl Targets {
    fn with<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn point(&self, name: &str) -> Option<(f32, f32)> {
        self.with(|i| i.points.get(name).copied())
    }

    /// The facts at each shot.
    pub fn shots(&self) -> Vec<(String, Facts)> {
        self.with(|i| i.shots.clone())
    }

    /// The UI panel that records the targets: drawn after the editor's.
    pub fn panel(&self) -> impl FnMut(&mut Im<'_>, &mut World) + Send + 'static {
        let targets = self.clone();
        move |im, world| targets.with(|inner| record(inner, im.ui(), world))
    }
}

fn center(
    ui: &Ui,
    node: Option<pragma_engine::ui::pragma_ui::core::id::NodeId>,
) -> Option<(f32, f32)> {
    let c = node.and_then(|n| ui.rect(n)).map(Rect::center)?;
    Some((c.x, c.y))
}

/// A world point in logical pixels of the window, through the scene view.
fn world_to_ui(ed: &Editor, p: Vec3) -> Option<(f32, f32)> {
    let rect = ed.nodes().viewport.as_ref()?.rect;
    let size = ed.viewport_size();
    let (x, y, _) = ed.camera.view().project(size, p)?;
    #[allow(clippy::cast_precision_loss)]
    let s = size.width as f32 / rect.width().max(1.0);
    Some((rect.min.x + x / s, rect.min.y + y / s))
}

/// Records this frame's targets and facts.
fn record(inner: &mut Inner, ui: &Ui, world: &World) {
    let Some(editor) = world.resource::<EditorResource>() else {
        return;
    };
    let Some(scene) = world.resource::<SceneEntities>().map(|s| *s) else {
        return;
    };
    let ed = &editor.0;
    let nodes = ed.nodes();
    let mut points = BTreeMap::new();
    let mut put = |name: &'static str, p: Option<(f32, f32)>| {
        if let Some(p) = p {
            points.insert(name, p);
        }
    };
    for name in ["undo", "redo", "mode", "play", "step"] {
        put(name, center(ui, nodes.button(name)));
    }
    let pos = |e: SceneId| {
        pragma_engine_editor::pragma_editor::world_transform(world, resolve(world, e).ok()?)
    };
    put(
        "crate",
        pos(scene.crate_box).and_then(|t| world_to_ui(ed, t.translation)),
    );
    // The ball's hierarchy row (every parent is expanded).
    if let Some((list, _)) = nodes.tree_list
        && let Some(list) = ui.rect(list)
        && let Some(i) = hierarchy_rows(world)
            .iter()
            .position(|r| r.entity == scene.ball)
    {
        let r = nodes.tree_row_rect(list, i);
        put("row_ball", Some((r.min.x + 50.0, r.center().y)));
    }
    // The gizmo's handles, and the drags along them from where they started.
    if let Some(frame) = ed.gizmo_frame(world) {
        if inner.progress <= 0.0 {
            inner.anchor = Some((frame.origin, frame.scale));
        }
        let diagonal = Vec3::new(1.0, 0.0, 1.0).normalize_or(Vec3::X);
        put(
            "gizmo_x",
            world_to_ui(ed, frame.origin + Vec3::X * frame.scale * 0.7),
        );
        put(
            "ring_y",
            world_to_ui(ed, frame.origin + diagonal * frame.scale),
        );
        if let Some((origin, scale)) = inner.anchor {
            let k = inner.progress;
            put(
                "gizmo_drag",
                world_to_ui(ed, origin + Vec3::X * (scale * 0.7 + 2.0 * k)),
            );
            let turn = Quat::from_rotation_y((-60.0 * k).to_radians());
            put(
                "ring_drag",
                world_to_ui(ed, origin + turn * diagonal * scale),
            );
        }
    }
    // The middle of the translation row's value column: its Y.
    let field = nodes.field("pragma.Transform.translation").and_then(|row| {
        let tree = ui.tree();
        let value = tree.next_sibling(tree.first_child(row)?)?;
        let r = ui.rect(value)?;
        Some((r.min.x + r.width() * 0.5, r.center().y))
    });
    put("field_y", field);
    let tab = nodes
        .tabs
        .iter()
        .find(|(t, _)| *t == tabs::STATS)
        .map(|(_, n)| *n);
    put("tab_stats", center(ui, tab));
    let dock = nodes
        .shown
        .iter()
        .find(|(t, _)| *t == tabs::HIERARCHY)
        .map(|(_, r)| (r.center().x, r.min.y + r.height() * 0.6));
    put("dock_hierarchy", dock);
    put(
        "viewport",
        nodes
            .viewport
            .as_ref()
            .map(|v| (v.rect.center().x, v.rect.center().y)),
    );
    inner.points = points;

    let steps = world.resource::<PhysicsStats>().map_or(0, |s| s.steps);
    let layout = &ed.panels.layout;
    let hierarchy_dock_tabs = match layout
        .find(tabs::HIERARCHY)
        .and_then(|path| layout.node(&path))
    {
        Some(DockNode::Tabs { tabs, .. }) => tabs.len(),
        _ => 0,
    };
    inner.facts = Facts {
        selected: ed.selection.primary(),
        undo: ed.history.undo_len(),
        redo: ed.history.redo_len(),
        ball: resolve(world, scene.ball)
            .ok()
            .and_then(|e| world.get::<Transform>(e))
            .copied(),
        steps,
        viewport: (ed.viewport_size().width, ed.viewport_size().height),
        hierarchy_dock_tabs,
        log: ed.log.len(),
        errors: ed.errors(),
    };
}

/// One step of the script.
#[derive(Debug, Clone, Copy)]
enum Step {
    /// Nothing happens for this many frames.
    Wait(u64),
    /// The pointer glides to a target over this many frames (with a button held: a drag).
    Move(&'static str, u64),
    /// The primary button goes down, and up in the next frame.
    Click,
    /// The primary button goes down.
    Press,
    /// The primary button goes up; a drag along a gizmo ends.
    Release,
    /// The pointer follows a moving target over this many frames, the drag's progress going
    /// from 0 to 1 (a gizmo drag along a world path).
    Follow(&'static str, u64),
    /// The pointer moves by `(dx, dy)` logical pixels per frame for this many frames.
    Nudge(f32, f32, u64),
    /// This frame is also saved as `shots/NN_name.png`, and the facts are recorded.
    Shot(&'static str),
    /// The window is asked for this inner size in logical pixels.
    Resize(f64, f64),
}

/// The session: about eighteen seconds at 30 frames per second.
const SCRIPT: &[Step] = &[
    Step::Wait(20),
    Step::Shot("editor"),
    // A click on the crate in the viewport: the renderer's pick selects it, outlined.
    Step::Move("crate", 16),
    Step::Click,
    Step::Wait(10),
    Step::Shot("pick"),
    // The first ball in the hierarchy.
    Step::Move("row_ball", 16),
    Step::Click,
    Step::Wait(8),
    Step::Shot("hierarchy"),
    // The translate gizmo: the X handle, two metres along X.
    Step::Move("gizmo_x", 14),
    Step::Press,
    Step::Follow("gizmo_drag", 30),
    Step::Release,
    Step::Wait(6),
    Step::Shot("gizmo_move"),
    // The rotate gizmo: the toolbar's mode button, then the Y ring by 60°.
    Step::Move("mode", 12),
    Step::Click,
    Step::Wait(4),
    Step::Move("ring_y", 12),
    Step::Press,
    Step::Follow("ring_drag", 26),
    Step::Release,
    Step::Wait(6),
    Step::Shot("gizmo_rotate"),
    // The inspector: drag the translation's Y up.
    Step::Move("field_y", 14),
    Step::Press,
    Step::Nudge(2.5, 0.0, 24),
    Step::Release,
    Step::Wait(6),
    Step::Shot("inspector"),
    // Undo the three edits, redo one.
    Step::Move("undo", 14),
    Step::Click,
    Step::Wait(5),
    Step::Move("undo", 3),
    Step::Click,
    Step::Wait(5),
    Step::Move("undo", 3),
    Step::Click,
    Step::Wait(8),
    Step::Shot("undo"),
    Step::Move("redo", 10),
    Step::Click,
    Step::Wait(8),
    Step::Shot("redo"),
    // Play: the balls fall; pause; three single steps.
    Step::Move("play", 14),
    Step::Click,
    Step::Wait(45),
    Step::Shot("play"),
    Step::Click,
    Step::Wait(4),
    Step::Shot("paused"),
    Step::Move("step", 8),
    Step::Click,
    Step::Wait(4),
    Step::Click,
    Step::Wait(4),
    Step::Click,
    Step::Wait(6),
    Step::Shot("step"),
    // The stats tab dragged into the hierarchy's dock.
    Step::Move("tab_stats", 14),
    Step::Press,
    Step::Move("dock_hierarchy", 20),
    Step::Release,
    Step::Wait(8),
    Step::Shot("dock"),
    // A smaller window, then back.
    Step::Move("viewport", 10),
    Step::Resize(1100.0, 680.0),
    Step::Wait(14),
    Step::Shot("resized"),
    Step::Resize(1280.0, 800.0),
    Step::Wait(12),
    Step::Shot("restored"),
    Step::Wait(4),
];

/// The frames the script takes.
pub fn script_frames() -> u64 {
    SCRIPT
        .iter()
        .map(|step| match *step {
            Step::Wait(n) | Step::Move(_, n) | Step::Follow(_, n) | Step::Nudge(_, _, n) => n,
            Step::Click => 2,
            Step::Press | Step::Release | Step::Shot(_) => 1,
            Step::Resize(..) => 0,
        })
        .sum()
}

/// The script's state between frames.
#[derive(Debug)]
pub struct Script {
    window: WindowId,
    targets: Targets,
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
    /// The script for `window`, aiming at `targets`.
    pub fn new(window: WindowId, targets: Targets, scale: f64) -> Self {
        Self {
            window,
            targets,
            step: 0,
            elapsed: 0,
            pointer: (640.0 * scale, 760.0 * scale),
            from: (640.0 * scale, 760.0 * scale),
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

    /// The physical position of a target.
    fn at(&self, name: &str) -> Option<(f64, f64)> {
        let (x, y) = self.targets.point(name)?;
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
            if !matches!(step, Step::Resize(..)) {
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
                if let Some(to) = self.at(name) {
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
            Step::Press => {
                self.button(ButtonState::Pressed, out);
                true
            }
            Step::Release => {
                self.button(ButtonState::Released, out);
                self.targets.with(|i| i.progress = 0.0);
                true
            }
            Step::Follow(name, n) => {
                // The target of the progress set last frame (the panel computed it since).
                if let Some(to) = self.at(name) {
                    self.moved(to, out);
                }
                let k = (t + 1) as f32 / n.max(1) as f32;
                let k = k * k * (3.0 - 2.0 * k);
                self.targets.with(|i| i.progress = k.max(1e-3));
                t + 1 >= n
            }
            Step::Nudge(dx, dy, n) => {
                let p = (
                    self.pointer.0 + f64::from(dx) * self.scale,
                    self.pointer.1 + f64::from(dy) * self.scale,
                );
                self.moved(p, out);
                t + 1 >= n
            }
            Step::Shot(name) => {
                self.taken += 1;
                let label = format!("{:02}_{name}", self.taken);
                self.shots
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(frame, label);
                self.targets.with(|i| {
                    let facts = i.facts.clone();
                    tracing::info!(target: "pragma-editor.demo", "shot '{name}' at frame {frame}: {facts:?}");
                    i.shots.push((name.to_owned(), facts));
                });
                true
            }
            Step::Resize(width, height) => {
                self.resize.set(Some(LogicalSize { width, height }));
                tracing::info!(target: "pragma-editor.demo", "window resized to {width}×{height}");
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
        tracing::warn!(target: "pragma-editor.demo", "resize: {error}");
    }
}

/// Checks the session's facts; the failures as text.
pub fn check(shots: &[(String, Facts)], scene: SceneEntities) -> Vec<String> {
    let at = |name: &str| shots.iter().find(|(n, _)| n == name).map(|(_, f)| f);
    let mut failures = Vec::new();
    let mut expect = |ok: bool, what: String| {
        if !ok {
            failures.push(what);
        }
    };
    let start = at("editor").and_then(|f| f.ball);
    if let Some(f) = at("pick") {
        expect(
            f.selected == Some(scene.crate_box),
            format!("the pick selected {:?}, not the crate", f.selected),
        );
    }
    if let Some(f) = at("hierarchy") {
        expect(
            f.selected == Some(scene.ball),
            format!("the hierarchy selected {:?}, not the ball", f.selected),
        );
    }
    if let (Some(f), Some(start)) = (at("gizmo_move"), start) {
        let moved = f
            .ball
            .map_or(0.0, |t| t.translation.x - start.translation.x);
        expect(
            (1.0..3.0).contains(&moved) && f.undo == 1,
            format!(
                "the translate gizmo moved the ball by {moved} ({} undo)",
                f.undo
            ),
        );
    }
    if let (Some(f), Some(start)) = (at("gizmo_rotate"), start) {
        let turned = f
            .ball
            .map_or(0.0, |t| t.rotation.angle_between(start.rotation));
        expect(
            turned > 0.3 && f.undo == 2,
            format!(
                "the rotate gizmo turned the ball by {turned} rad ({} undo)",
                f.undo
            ),
        );
    }
    if let (Some(f), Some(before)) = (at("inspector"), at("gizmo_rotate").and_then(|f| f.ball)) {
        let raised = f
            .ball
            .map_or(0.0, |t| t.translation.y - before.translation.y);
        expect(
            raised > 0.05 && f.undo == 3,
            format!(
                "the inspector raised the ball by {raised} ({} undo)",
                f.undo
            ),
        );
    }
    if let Some(f) = at("undo") {
        expect(
            f.ball == start && f.undo == 0 && f.redo == 3,
            format!(
                "three undos left {:?} ({} undo, {} redo), not {start:?}",
                f.ball, f.undo, f.redo
            ),
        );
    }
    if let Some(f) = at("redo") {
        expect(
            f.undo == 1 && f.redo == 2,
            format!("redo: {} undo, {} redo", f.undo, f.redo),
        );
    }
    if let (Some(play), Some(redo)) = (at("play"), at("redo")) {
        expect(
            play.steps > redo.steps + 20,
            format!("playing stepped {} times", play.steps - redo.steps),
        );
    }
    if let (Some(step), Some(paused)) = (at("step"), at("paused")) {
        expect(
            step.steps == paused.steps + 3,
            format!("three single steps ran {} steps", step.steps - paused.steps),
        );
    }
    if let Some(f) = at("dock") {
        expect(
            f.hierarchy_dock_tabs == 2,
            format!("the hierarchy's dock has {} tabs", f.hierarchy_dock_tabs),
        );
    }
    if let (Some(resized), Some(restored)) = (at("resized"), at("restored")) {
        expect(
            resized.viewport.0 < restored.viewport.0,
            format!(
                "the viewport did not follow the window: {:?} then {:?}",
                resized.viewport, restored.viewport
            ),
        );
    }
    if let Some(last) = shots.last().map(|(_, f)| f) {
        expect(
            last.errors == 0 && last.log > 10,
            format!("{} editor errors, {} log records", last.errors, last.log),
        );
    }
    failures
}
