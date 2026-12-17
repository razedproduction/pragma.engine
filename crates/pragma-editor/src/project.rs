//! Project I/O lives at the runner boundary.
use pragma_engine::{
    models::{Models, hierarchy},
    pragma_core::tasks::AsyncHandle,
    pragma_ecs::{EventCursor, Events},
    pragma_platform::PlatformEvent,
    pragma_runtime::scene::SceneData,
    prelude::*,
};
use pragma_engine_editor::pragma_editor::{
    EditorResource,
    core::{EditorRequest, Import},
};
use std::path::PathBuf;

pub struct Imported(u64, Result<SceneData, String>);
pub struct Project {
    // New and Open both clear history, including reopening the same file.
    // Count intervening edits conservatively, excluding our own insertions so
    // multiple dropped files can finish on different frames.
    revision: u64,
    epoch: u64,
    root: PathBuf,
    models: Models,
    primitives: crate::scene::Primitives,
    drops: EventCursor<PlatformEvent>,
    imports: EventCursor<Import>,
    results: EventCursor<Imported>,
    pending: Vec<(u64, AsyncHandle<Result<SceneData, String>>)>,
}
impl Project {
    pub fn new(app: &App, root: PathBuf) -> Self {
        Self {
            models: Models::new(app.executor().clone(), root.clone()),
            revision: 0,
            epoch: 0,
            root,
            primitives: Default::default(),
            drops: EventCursor::default(),
            imports: EventCursor::default(),
            results: EventCursor::default(),
            pending: Vec::new(),
        }
    }
    pub fn frame(&mut self, app: &mut App, input: &mut FrameInput) {
        crate::editor_input(app, input);
        if let Err(e) = self.update(app, input) {
            tracing::error!("{e}");
        }
    }
    fn update(&mut self, app: &mut App, input: &mut FrameInput) -> Result<(), RuntimeError> {
        let executor = app.executor().clone();
        let world = app.world_mut();
        let Some(mut editor) = world.remove_resource::<EditorResource>() else {
            return Ok(());
        };
        let requested = self.epoch;
        if let Some(events) = world.resource::<Events<PlatformEvent>>() {
            for event in self.drops.read(&events) {
                if let PlatformEvent::FileDropped { path, .. } = event {
                    editor.0.request(EditorRequest::Import(path.clone()));
                }
            }
        }
        if let Some(events) = world.resource::<Events<Import>>() {
            for Import(file) in self.imports.read(&events) {
                if self.pending.len() >= 8 {
                    tracing::warn!("import queue full");
                    continue;
                }
                let root = self.root.clone();
                let file = file.clone();
                self.pending.push((
                    requested,
                    executor.unblock(move || {
                        let (source, scene) = pragma_engine::assets::copy_model(&root, &file)
                            .map_err(|e| format!("{}: {e}", file.display()))?;
                        hierarchy(&source, &scene)
                    }),
                ));
            }
        }
        let mut ready = Vec::new();
        if let Some(events) = world.resource::<Events<Imported>>() {
            for Imported(revision, result) in self.results.read(&events) {
                ready.push((*revision, result.clone()));
            }
        }
        if !ready.is_empty() {
            editor.0.apply(world);
        }
        if self.revision != editor.0.history.revision() {
            self.epoch = self.epoch.wrapping_add(1);
        }
        if !ready.is_empty() {
            let current = self.epoch;
            for (revision, result) in ready {
                match result {
                    Ok(scene) if revision == current => {
                        tracing::info!("importing {} entities", scene.entities.len());
                        editor.0.request(EditorRequest::Instantiate {
                            scene,
                            parent: None,
                        });
                    }
                    Ok(_) => tracing::warn!("scene changed during import, skipping insertion"),
                    Err(e) => tracing::error!("import failed: {e}"),
                }
            }
            editor.0.apply(world);
        }
        self.revision = editor.0.history.revision();
        world.insert_resource(editor);
        let mut delivered = Ok(());
        self.pending.retain_mut(|(rev, job)| {
            if let Some(result) = job.poll_ready() {
                if let Err(error) = input.events.send(Imported(
                    *rev,
                    result.unwrap_or_else(|e| Err(e.to_string())),
                )) {
                    delivered = Err(error);
                }
                false
            } else {
                true
            }
        });
        delivered?;
        self.models.frame(world, input)?;
        self.primitives.frame(world)
    }
}
