//! The sandbox's debug panels (stage E2): frame and phase times, counters, the debug layers and
//! the simulation's controls, on pragma_ui's immediate facade over the scene.

// Statistics in floating point; the panels are small and fixed.
#![allow(clippy::arithmetic_side_effects)]

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use pragma_engine::pragma_ecs::World;
use pragma_engine::prelude::*;
use pragma_engine::ui::UiPanel;
use pragma_engine::ui::pragma_ui::core::geometry::Rect;
use pragma_engine::ui::pragma_ui::core::id::NodeId;

use crate::scene::{self, Action, CameraMode, Sandbox};

/// Where the panels' widgets are, in logical pixels, by name: shared with a scripted pointer
/// (`--demo`).
#[derive(Debug, Clone, Default)]
pub struct DemoTargets(Arc<Mutex<BTreeMap<&'static str, Rect>>>);

impl DemoTargets {
    fn set(&self, name: &'static str, rect: Rect) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name, rect);
    }

    /// A widget's rectangle.
    pub fn rect(&self, name: &str) -> Option<Rect> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .copied()
    }
}

/// The debug layers the panel toggles, with their labels.
const LAYERS: [(&str, DebugLayer, &str); 5] = [
    ("grid", DebugLayer::GRID, "Grid / Сетка"),
    (
        "colliders",
        DebugLayer::PHYSICS_COLLIDERS,
        "Colliders / Коллайдеры",
    ),
    (
        "contacts",
        DebugLayer::PHYSICS_CONTACTS,
        "Contacts / Контакты",
    ),
    ("axes", DebugLayer::GIZMOS, "Axes / Оси"),
    ("default", DebugLayer::DEFAULT, "DebugDraw (default)"),
];

/// The frames the frame-time average covers.
const AVERAGE: usize = 30;

/// What the panels show, read from the world before they are built.
#[derive(Debug, Default)]
struct Snapshot {
    report: Option<RuntimeReport>,
    paused: bool,
    scale: f64,
    camera: Option<CameraMode>,
    entities: usize,
    physics: Option<PhysicsStats>,
    render: Option<pragma_engine::renderer::pragma_renderer::core::FrameCounters>,
    layers: DebugLayers,
    window: Option<WindowState>,
    ui: UiStats,
}

impl Snapshot {
    fn read(world: &World) -> Self {
        let sandbox = world.resource::<Sandbox>();
        Self {
            report: world.resource::<RuntimeReport>().map(|r| r.clone()),
            paused: sandbox.as_ref().is_some_and(|s| s.paused),
            scale: sandbox.as_ref().map_or(1.0, |s| s.scale),
            camera: sandbox.as_ref().map(|s| s.mode),
            entities: sandbox.as_ref().map_or(0, |s| s.entities),
            physics: world.resource::<PhysicsStats>().map(|s| *s),
            render: world
                .resource::<RenderStats>()
                .and_then(|s| s.last.as_ref().map(|r| r.counters)),
            layers: world
                .resource::<DebugDraw>()
                .map_or(DebugLayers::ALL, |d| d.layers()),
            window: world.resource::<WindowState>().map(|w| *w),
            ui: world
                .resource::<UiStats>()
                .map(|s| s.clone())
                .unwrap_or_default(),
        }
    }
}

/// The sandbox's panels: a [`UiPanel`] of the UI module.
#[derive(Debug, Default)]
pub struct Panels {
    targets: Option<DemoTargets>,
    /// The last frames' real durations.
    frames: VecDeque<Duration>,
}

impl Panels {
    /// The panels, recording their widgets' places in `targets`.
    pub fn new(targets: Option<DemoTargets>) -> Self {
        Self {
            targets,
            frames: VecDeque::with_capacity(AVERAGE),
        }
    }

    fn target(&self, im: &Im<'_>, name: &'static str, node: NodeId) {
        if let (Some(targets), Some(rect)) = (&self.targets, im.ui().rect(node)) {
            targets.set(name, rect);
        }
    }

    /// The average frame time over the last frames, in seconds.
    fn average(&mut self, world: &World) -> f64 {
        if let Some(time) = world.resource::<FrameTime>() {
            if self.frames.len() == AVERAGE {
                self.frames.pop_front();
            }
            self.frames.push_back(time.real_delta);
        }
        let sum: Duration = self.frames.iter().sum();
        sum.as_secs_f64() / self.frames.len().max(1) as f64
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

impl UiPanel for Panels {
    fn show(&mut self, im: &mut Im<'_>, world: &mut World) {
        let snapshot = Snapshot::read(world);
        let average = self.average(world);
        let mut actions = Vec::new();
        im.overlay(|im| {
            im.floating("Frame / Кадр", Anchor::TopLeft(12.0, 12.0), |im| {
                self.frame_panel(im, &snapshot, average);
            });
            im.floating(
                "Simulation / Симуляция",
                Anchor::TopRight(12.0, 12.0),
                |im| self.control_panel(im, &snapshot, &mut actions),
            );
            // The keys when there is room for them below the frame panel.
            if snapshot.ui.viewport.1 >= 560.0 {
                im.floating(
                    "Keys / Клавиши",
                    Anchor::BottomLeft(12.0, 12.0),
                    |im| {
                        im.small("RMB + mouse: look · WASD QE: fly · Tab: fly / orbit");
                        im.small(
                            "Space: pause · N: step · [ ] \\: time scale · 1–5: layers · R: reset",
                        );
                    },
                );
            }
        });
        scene::act(world, &actions);
    }
}

impl Panels {
    fn frame_panel(&self, im: &mut Im<'_>, s: &Snapshot, average: f64) {
        let fps = if average > 0.0 { 1.0 / average } else { 0.0 };
        im.label(&format!("{fps:.0} fps · {:.2} ms", average * 1000.0));
        if let Some(report) = &s.report {
            im.small(&format!(
                "frame {} · {:.2} ms (CPU) · fixed steps {}",
                report.frame.get(),
                ms(report.frame_time),
                report.fixed_steps
            ));
            im.separator();
            for (phase, duration) in report.phases.iter() {
                im.id(phase.name()).small(&format!(
                    "{:<11} {:7.3} ms",
                    phase.name(),
                    ms(*duration)
                ));
            }
            im.small(&format!(
                "{:<11} {:7.3} ms",
                "Render",
                ms(report.render_stage)
            ));
        }
        im.separator();
        im.label(&format!("Entities / Сущности: {}", s.entities));
        if let Some(physics) = &s.physics {
            im.small(&format!(
                "bodies {} · contacts {} · steps {}",
                physics.bodies, physics.contacts, physics.steps
            ));
        }
        if let Some(c) = &s.render {
            im.small(&format!(
                "draws {} · instances {} · lines {} · UI batches {}",
                c.draws, c.instances, c.debug_lines, c.ui_batches
            ));
        }
        if let Some(window) = &s.window {
            im.small(&format!(
                "window {}×{} · scale {:.2} · UI {:.0}×{:.0} pt",
                window.size.width,
                window.size.height,
                window.scale_factor,
                s.ui.viewport.0,
                s.ui.viewport.1
            ));
        }
    }

    fn control_panel(&self, im: &mut Im<'_>, s: &Snapshot, actions: &mut Vec<Action>) {
        im.row(|im| {
            let pause = im.button(if s.paused {
                "Play / Пуск"
            } else {
                "Pause / Пауза"
            });
            self.target(im, "pause", pause.node);
            if pause.clicked {
                actions.push(Action::Pause(!s.paused));
            }
            let step = im.button("Step / Шаг");
            self.target(im, "step", step.node);
            if step.clicked {
                actions.push(Action::Step);
            }
            let reset = im.button("Reset");
            self.target(im, "reset", reset.node);
            if reset.clicked {
                actions.push(Action::Reset);
            }
        });
        let state = if s.paused {
            "paused / пауза"
        } else {
            "running / идёт"
        };
        im.small(&format!("{state} · time scale ×{:.2}", s.scale));
        let mut scale = s.scale as f32;
        let slider = im.slider("Time scale", &mut scale, 0.0..=2.0);
        self.target(im, "scale", slider.node);
        if slider.changed {
            actions.push(Action::Scale(f64::from(scale)));
        }
        im.row(|im| {
            for (name, value, text) in [
                ("x0.25", 0.25, "×¼"),
                ("x0.5", 0.5, "×½"),
                ("x1", 1.0, "×1"),
                ("x2", 2.0, "×2"),
            ] {
                let button = im.id(name).button(text);
                self.target(im, name, button.node);
                if button.clicked {
                    actions.push(Action::Scale(value));
                }
            }
        });
        im.separator();
        im.small("Debug layers / Отладочные слои");
        for (name, layer, text) in LAYERS {
            let mut shown = s.layers.contains(layer);
            let checkbox = im.id(name).checkbox(text, &mut shown);
            self.target(im, name, checkbox.node);
            if checkbox.changed {
                actions.push(Action::Layer(layer, shown));
            }
        }
        im.separator();
        let camera = match s.camera {
            Some(CameraMode::Orbit) => "Camera: orbit / орбита",
            _ => "Camera: fly / полёт",
        };
        let button = im.button(camera);
        self.target(im, "camera", button.node);
        if button.clicked {
            actions.push(Action::Camera);
        }
    }
}
