# pragma.engine roadmap: the editor first

The goal of the first stage is a **minimal working editor** in which the components can be
debugged visually (DECISIONS #3). Every component contributes an **editor slice**: items of its
own milestones pulled ahead of order, with the final shape of the public API and the full rules
of its repository. Each slice is in that repository's roadmap and done by its process (upstream
first, as runtime DECISIONS #35):

| Repository | Where the slice is |
|---|---|
| pragma.component-ecs | `docs/roadmap.md`, 1.1.0 (E1, released) and 1.2.0 (E2–E4) |
| pragma.component-math | `docs/roadmap.md`, "Editor slice" |
| pragma.component-platform | `docs/roadmap.md`, M1 |
| pragma.component-input | `docs/roadmap.md`, M1 |
| pragma.component-assets | `docs/roadmap.md`, M1 (stage E4) |
| pragma.component-runtime | `docs/roadmap.md`, "Editor slice" |
| pragma.component-renderer | `docs/roadmap.md`, "Editor slice" R1–R3 |
| pragma.component-ui | `docs/roadmap.md`, "Editor slice" U1–U5 |
| pragma.component-editor | `docs/roadmap.md`, M1–M2 |

This document is the overview; where it and a repository's roadmap differ, the repository's
roadmap is the source.

Legend: ✅ done · 🚧 in progress · 📋 planned

| Stage | What you see | Status |
|---|---|---|
| E0 | Foundations: a window cleared by the RHI from this repository | ✅ |
| E1 | **Sandbox**: an ECS scene of primitives, a free camera, a grid, `DebugDraw`, physics debug | 🚧 |
| E2 | **First UI**: immediate debug panels in the sandbox (frame stats, toggles, play/pause/step) | 📋 |
| E3 | **Editor shell**: viewport, hierarchy, inspector, log, docking, selection, picking, gizmo, undo | 📋 |
| E4 | **Editing and debugging**: scenes saved and loaded, play mode with restore, assets, replay | 📋 |

## Critical path

```
ecs E1 ─► runtime M1 ─► runtime transforms ─┐
math M1–M2 ───────────► renderer slice R1 ──┼─► E1 sandbox ─┐
platform slice, input slice ────────────────┘               │
ui U1 core ─► U2 layout+paint ─► U3 text ─► U4 input+facade ─┼─► E2 ─► U5 tool widgets ─► E3 ─► E4
renderer R2 UI path ─► ui renderer bridge ──────────────────┘
runtime reflection ADR (DECISIONS #7) ─► registry + derive ─────────────────────────────► E3
```

The **UI chain is the longest** (DECISIONS #4): it starts in E0, headless (`ui_sim`, no GPU), in
parallel with everything else.

## Parallel streams

| Stream | Repositories | Stages |
|---|---|---|
| A. Engine core | ecs, runtime | E0–E1, reflection for E3, scenes for E4 |
| B. Window and input | platform, input | E0–E1 |
| C. Picture | math, renderer | E0–E2 (UI path), E3 (render to texture, picking) |
| D. UI | ui | E0–E3, the longest |
| E. Assembly | this repository, editor | E0 onward: integration modules, sandbox, binaries |

---

## E0 — Foundations

**pragma.engine**
- [x] Workspace and CI with the siblings' rules (DECISIONS #8, #9): `pragma_engine_core`, the
      `pragma_engine` facade; the integration modules and the binaries `sandbox`,
      `pragma-editor`, `pragma-player` join with their stages (`layers.toml`)
- [x] CI access to the sibling repositories (DECISIONS #10–#12): public since 2026-12-14, fetched
      without a token
- [x] Example `clear`: a platform window and a `pragma_rhi` surface cleared every frame, resize
      and minimize handled; in CI on Win32 (WARP), X11 and Wayland (lavapipe)

**pragma.component-ecs**
- [x] E1: schedule option without the automatic event update, `World::update_events` (blocks
      runtime M1; issue ecs#14; ecs PR #18)
- [ ] E2: per-system enable flag (wanted by the editor's pause of single modules; issue ecs#15);
      moved to ecs 1.2.0 with E3–E4 (1.1.0 released with E1 only)

**pragma.component-math** (slice = M1, M2 and a part of M3)
- [x] M1: the scalar layer, vectors, `Rect` (math PR #3)
- [ ] M2: quaternions, matrices, projections, `Affine2` (in progress, branch `claude/math-m2`)
- [ ] From M3: `Aabb`, `Ray`, ray/box and ray/sphere tests (picking, gizmos)

**pragma.component-platform** (= its M1; platform PR #2)
- [x] Windows: create, resize, minimize, close; DPI and scale factor; `raw-window-handle`
- [x] The runner-friendly loop of PL1: non-blocking pump or a per-frame callback, events as data,
      errors as values; focus, minimize, restore; the per-user data directory
- [x] Cursor visibility and grab (fly camera); clipboard text later (platform M2, E3)
- [x] Decision in the platform: `winit` behind the platform's own API (platform DECISIONS #3)

**pragma.component-input** (= its M1; input PR #1)
- [x] Keyboard and mouse state from platform events: pressed, just pressed, released, mouse
      delta, wheel, text input events for the UI
- [ ] Gamepads and action maps later (not needed by the editor)

**pragma.component-runtime** (= M1; runtime PR #3, release 0.1.0 in PR #4)
- [x] `App`, modules and their graph, phases on `pragma_ecs` schedules, time and clocks, fixed
      step, the headless runner, `RuntimeReport`
- [ ] A runner hook for the engine's platform runner (the runner itself is
      `pragma_engine_platform` here, DECISIONS #2)

**pragma.component-ui** (U1, headless; ui PR #2)
- [x] From M1: geometry and color, ids, the node tree, behaviors, `UiCommands`, `UiInput`,
      `UiOutput`, `UiReport`, the transactional `Cx`, panic containment, `Ui::frame` skeleton,
      `UiTester`
- [x] Proposal for the UI repository: the reactive runtime (signals, memos, effects) may follow
      the immediate facade, since the editor slice uses only the facade; accepted (ui DECISIONS #56)

## E1 — Sandbox

**pragma.component-renderer** (slice R1, renderer PR #3)
- [x] From M1: `Renderer`, surfaces, frames in flight, `render` → `FrameReport`; the render
      graph with its final API and simple internals (no compilation cache, no transient pool
      reuse); `SceneCommands` skeleton
- [x] From M2: `MeshId`, `TextureId`, validated `MeshData`/`ImageData`, uploads; WGSL modules
      without the full preprocessor; asset commands with reserved ids
- [x] From M3: mesh instances, lights, cameras; one directional light and a simple lit material;
      depth; sky / clear color; **debug lines and shapes**; a grid
- [ ] Asked by the engine: `SceneCommands` that is `Sync` (or a documented reason it is not), and
      primitive meshes (cube, sphere, plane, capsule) next to `MeshData`

**pragma.component-runtime** (branch `claude/runtime-e1`)
- [x] From M3: `Transform`, `GlobalTransform`, `Parent`, `Children`, hierarchy commands,
      propagation (without floating origin and interpolation); the engine pins the branch's
      commit until it is merged
- [ ] Catch panics in module callbacks (the full supervisor of M2 later)
- [ ] The runner hook (from M6), asked by the engine: a slot in `FrameInput` for a runner's
      events (the platform events of the frame) and suspend / resume; until then
      `pragma_engine_platform` hands the events to the world right before the frame (DECISIONS #15)
- [ ] Asked by the engine: `ControlEvent::Step(n)`, exactly `n` fixed steps while paused (the
      sandbox's single step is one frame of time until then, DECISIONS #18); a place in
      `RuntimeReport` for an integration module's report (the renderer's `FrameReport`)

**pragma.component-physics**
- [ ] Nothing new: the current rapier steps once per call, which already satisfies P1 for the
      sandbox; the integration module calls it directly until physics M3

**pragma.engine** (DECISIONS #13–#18)
- [x] `pragma_engine_platform`: the platform runner on the main thread, window events into the
      frame (through `FrameInput` once the runtime's runner hook lands), suspend on minimize
- [x] `pragma_engine_input`: input state as resources
- [x] `pragma_engine_renderer`: extract `GlobalTransform` + mesh components into `SceneCommands`,
      the renderer in the render stage, `FrameReport` into `RenderStats` and render errors into
      the runtime report as faults
- [x] `pragma_engine_physics`: bodies and colliders from components, one step per `FixedUpdate`,
      pose writeback, debug draw of colliders and contacts
- [x] `DebugDraw` resource with layers (DECISIONS #5), drawn by the renderer's debug shapes
- [x] `sandbox`: primitives (cube, sphere, plane, capsule) generated in code, a fly / orbit
      camera, keyboard toggles: pause, single step, time scale, debug layers; its smoke run in CI
      on Win32 (WARP), X11 and Wayland (lavapipe)

**Done when:** the sandbox runs on Windows and Linux; a system can draw a line that appears the
same frame; a stack of falling physics boxes is visible with its colliders; pause and single
step work.

## E2 — First UI

**pragma.component-ui**
- [ ] U2, from M2: `flex`, `stack`, `absolute`; scroll containers; the measure protocol;
      `DrawList` (rounded rectangles, borders, images, 9-slice); `UiMesh` with batches and clips
- [ ] U3, from M3: fonts from bytes, one bundled open font with Latin and Cyrillic, shaping,
      simple line breaking and truncation, the coverage rasterizer, the glyph atlas; bidi,
      fallback chains and MSDF later
- [ ] U4, from M4: `UiInput` events, hit testing, capture and bubble, pointer capture, click and
      drag, sequential keyboard focus; styles through the Rust API and theme constants (PSS later)
- [ ] U4, from M5: **the immediate facade** with keys and reconciliation; label, button,
      checkbox, slider / drag value, single-line text field, collapsing header, scroll area; the
      default dark theme
- [ ] From M6: `pragma_ui_renderer` (`UiMesh` to the renderer's UI path, atlas pages by asset
      commands)

**pragma.component-renderer** (slice R2)
- [ ] From M4: the UI path (textured triangle lists with scissor rectangles after post, at native
      resolution)

**pragma.engine**
- [ ] `pragma_engine_ui`: `UiInput` from `FrameInput`, the UI frame in `Update`, `UiOutput` to the
      renderer
- [ ] Sandbox panels: frame time and phase times from `RuntimeReport`, entity count, debug layer
      toggles, play / pause / step / time scale

**Done when:** the sandbox shows its panels on a real window with DPI changes and resize handled.

## E3 — Editor shell

**pragma.component-runtime**
- [ ] The reflection ADR (DECISIONS #7), then from M4: `TypeRegistry` with stable names, field
      enumeration and typed field access, a derive macro; transform and core types registered

**pragma.component-ui** (U5, from M7)
- [ ] Tree with lazy children (hierarchy), virtualized list (log), menu bar and context menu,
      property grid (`Inspect` over the registry), docking within a root (splits and tabs)
- [ ] From M6: viewport nodes (a renderer texture inside the UI, with input forwarded)

**pragma.component-renderer** (slice R3)
- [ ] From M3: views on textures (the viewport panel); the object-id target and
      asynchronous `pick(view, x, y)`

**pragma.component-editor** (its own roadmap: E-slice of M1)
- [ ] The editor model: selection, the command stack with undo / redo, play / pause / step
- [ ] Panels: viewport, hierarchy, inspector, log, stats; the docked layout
- [ ] Tools: the viewport camera, translate and rotate gizmos (hit testing on math types),
      picking through a narrow viewport contract the engine implements

**pragma.engine**
- [ ] `pragma-editor`: the app with every integration module, the editor module and the viewport
      contract implemented over the renderer

**Done when:** an entity can be selected in the viewport or the hierarchy, moved with the gizmo,
edited in the inspector, and every change can be undone; the log shows `tracing` events.

## E4 — Editing and debugging

- [ ] runtime, from M4: scenes in the text encoding, save and load (no prefabs or migrations
      yet); snapshots for the play mode (state restored on stop)
- [ ] editor: add and remove components and entities, duplicate, reparent by drag and drop
- [ ] assets M1: a VFS over a directory, glTF meshes and PNG images, async loads with ids,
      hot reload notifications (runtime AS1)
- [ ] runtime, from M4: `FrameInput` recording and replay; the editor's timeline to scrub
      through recorded frames
- [ ] renderer, from M3: debug view modes (normals, overdraw, wireframe)
- [ ] `pragma-player`: the same app without the editor, loading a saved scene

## Deferred

Not needed for the editor and kept in the components' own order: runtime M2 (supervisor beyond
catching panics), M5 (settings, pacing); renderer clustered lighting, PBR tiers, shadows, 2D
lighting, effects; UI PSS, animation, accessibility, localization, bidi; audio, AI, animation;
the character and vehicle plugins; physics M1 and beyond (they continue in parallel).

## Ideas (not planned)

Ideas the owner has mentioned for later. They are **not decisions and not planned work**: nothing
here is scheduled, and each needs its own decisions before it becomes a stage.

### Scripting and a built-in IDE (idea, 2026-12-10)

A script editor in the editor, as in Godot: writing scripts for objects comfortably inside
`pragma-editor`. Open questions, deferred by the owner:

- **The language**: an own language in the spirit of GDScript, an embeddable pure-Rust language
  (Rune, Rhai), Rust with hot reload, or WebAssembly on a pure-Rust interpreter.
- **External editors**: whether the language analyzer is also an LSP server for VS Code and others.

A possible shape, if it goes ahead: a new component `pragma.component-script` (language, compiler,
VM, analyzer; headless), the IDE panels in pragma.component-editor (code editor, files,
diagnostics, debugger, hot reload), and `pragma_engine_script` here. Constraints from the
ecosystem: pure Rust (Lua is banned as C), deterministic scripts (replays, Moment Replay),
isolation with instruction limits. It would build on the UI's text editing (rope, virtualized
lines, rich spans, popups) and come after E3.

## Risks

| Risk | Mitigation |
|---|---|
| The UI chain is long and delays E2–E3 | Starts in E0 headless; the sandbox (E1) gives visual debugging meanwhile; the reactive runtime may follow the facade |
| A slice's API shape differs from the final one and forces rewrites | Slices implement the designed public types; only internals are simplified |
| Reflection designed three times (scenes, inspector, property grid) | One ADR before E3 (DECISIONS #7) |
| Integration modules drift from the runtime's phases | Runtime phases and the `Module` contract are fixed in runtime M1; modules here follow it |
