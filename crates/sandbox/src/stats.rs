//! Frame-time samples of a `--frames` run and their summary: the numbers behind the sandbox's
//! performance comparisons (debug layers on and off, docs/roadmap.md).

// Percentiles of a few thousand samples: indices and averages of small counts.
#![allow(clippy::arithmetic_side_effects)]

use std::time::Duration;

use pragma_engine::pragma_ecs::World;
use pragma_engine::prelude::*;

/// One frame's times, from the runtime's report of the frame before.
#[derive(Debug, Clone, Copy, Default)]
struct Sample {
    /// The real time between two frames (CPU and GPU, what the fps counter shows).
    real: Duration,
    /// The wall time of the frame's systems and render stage (CPU).
    cpu: Duration,
    /// `PostUpdate`: the debug shapes of physics are drawn here.
    post_update: Duration,
    /// `Extract`: the debug shapes into the renderer's commands.
    extract: Duration,
    /// The render stage: the renderer's extract, prepare (debug tessellation) and submit.
    render: Duration,
    /// Debug line segments the renderer drew.
    debug_lines: u32,
}

/// Reads one time of a sample.
type Measure = fn(&Sample) -> Duration;

/// The samples of a run, preallocated for its frame limit: recording never allocates.
#[derive(Debug, Default)]
pub struct FrameSamples {
    samples: Vec<Sample>,
    last: u64,
}

impl FrameSamples {
    /// Room for `frames` samples; none when the run has no frame limit.
    pub fn new(frames: Option<u64>) -> Self {
        let capacity = frames
            .and_then(|f| usize::try_from(f).ok())
            .unwrap_or(0)
            .min(1 << 20);
        let mut samples = Vec::new();
        if samples.try_reserve_exact(capacity).is_err() {
            samples = Vec::new();
        }
        Self { samples, last: 0 }
    }
}

/// The `First` step: the previous frame's report into the samples, while there is room.
pub fn sample(world: &mut World) {
    let Some(report) = world.resource::<RuntimeReport>().map(|r| {
        (
            r.frame.get(),
            Sample {
                real: r.real_delta,
                cpu: r.frame_time,
                post_update: r.phases.post_update,
                extract: r.phases.extract,
                render: r.render_stage,
                debug_lines: 0,
            },
        )
    }) else {
        return;
    };
    let lines = world
        .resource::<RenderStats>()
        .and_then(|s| s.last.as_ref().map(|r| r.counters.debug_lines))
        .unwrap_or(0);
    let Some(samples) = world.resource_mut::<FrameSamples>() else {
        return;
    };
    let (frame, mut sample) = report;
    if frame == samples.last && !samples.samples.is_empty() {
        return;
    }
    samples.last = frame;
    sample.debug_lines = lines;
    if samples.samples.len() < samples.samples.capacity() {
        samples.samples.push(sample);
    }
}

/// The summary of the samples after a warm-up, one line per measure.
pub fn report(world: &World) {
    let Some(samples) = world.resource::<FrameSamples>() else {
        return;
    };
    // The first frames compile pipelines and upload meshes: not the steady state.
    let warmup = (samples.samples.len() / 10).max(10);
    let steady = samples.samples.get(warmup..).unwrap_or_default();
    if steady.is_empty() {
        return;
    }
    println!(
        "sandbox: frame times over {} frames (after {warmup} warm-up frames), ms: mean p50 p95 p99 max",
        steady.len()
    );
    let measures: [(&str, Measure); 5] = [
        ("real", |s| s.real),
        ("cpu", |s| s.cpu),
        ("post_update", |s| s.post_update),
        ("extract", |s| s.extract),
        ("render", |s| s.render),
    ];
    let mut values: Vec<f64> = Vec::with_capacity(steady.len());
    for (name, measure) in measures {
        values.clear();
        values.extend(steady.iter().map(|s| measure(s).as_secs_f64() * 1000.0));
        values.sort_by(f64::total_cmp);
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        let at = |q: f64| {
            let index = ((values.len() - 1) as f64 * q).round() as usize;
            values.get(index).copied().unwrap_or(0.0)
        };
        println!(
            "sandbox:   {name:<11} {mean:8.3} {:8.3} {:8.3} {:8.3} {:8.3}",
            at(0.5),
            at(0.95),
            at(0.99),
            at(1.0)
        );
    }
    let lines = steady.iter().map(|s| u64::from(s.debug_lines)).max();
    let fps = steady.len() as f64 / steady.iter().map(|s| s.real.as_secs_f64()).sum::<f64>();
    println!(
        "sandbox:   {fps:.0} fps mean, at most {} debug lines a frame",
        lines.unwrap_or(0)
    );
}
