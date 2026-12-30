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
| E1 | **Sandbox**: an ECS scene of primitives, a free camera, a grid, `DebugDraw`, physics debug | ✅ |
| E2 | **First UI**: immediate debug panels in the sandbox (frame stats, toggles, play/pause/step) | ✅ |
| E3 | **Editor shell**: viewport, hierarchy, inspector, log, docking, selection, picking, gizmo, undo | ✅ |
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
- [x] Asked by the engine: `SceneCommands` that is `Sync`, and primitive meshes (cube, sphere,
      plane) next to `MeshData` — delivered with R2 (renderer DECISIONS #56); the sandbox keeps
      its own capsule

**pragma.component-runtime** (runtime PR #5, 0.2.0)
- [x] From M3: `Transform`, `GlobalTransform`, `Parent`, `Children`, hierarchy commands,
      propagation (without floating origin and interpolation)
- [x] Catch panics in module callbacks (the full supervisor of M2 later)
- [x] The runner hook (from M6): `FrameInput::events` for a runner's events, suspend / resume,
      `ControlEvent::Step(n)`, the data directory
- [ ] Asked by the engine: a place in `RuntimeReport` for an integration module's report (the
      renderer's `FrameReport`)

**pragma.component-physics**
- [ ] Nothing new: the current rapier steps once per call, which already satisfies P1 for the
      sandbox; the integration module calls it directly until physics M3

**pragma.engine** (DECISIONS #13–#18)
- [x] `pragma_engine_platform`: the platform runner on the main thread, window events into
      `FrameInput`, suspend on minimize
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
- [x] U2, from M2: `flex`, `stack`, `absolute`; scroll containers; the measure protocol;
      `DrawList` (rounded rectangles, borders, images, 9-slice); `UiMesh` with batches and clips
- [x] U3, from M3: fonts from bytes, one bundled open font with Latin and Cyrillic, shaping,
      simple line breaking and truncation, the coverage rasterizer, the glyph atlas; bidi,
      fallback chains and MSDF later
- [x] U4, from M4: `UiInput` events, hit testing, capture and bubble, pointer capture, click and
      drag, sequential keyboard focus; styles through the Rust API and theme constants (PSS later)
- [x] U4, from M5: **the immediate facade** with keys and reconciliation; label, button,
      checkbox, slider / drag value, single-line text field, collapsing header, scroll area; the
      default dark theme
- [x] From M6: `pragma_ui_renderer` (`UiMesh` to the renderer's UI path, atlas pages by asset
      commands): U4b, ui PR #4

**pragma.component-renderer** (slice R2)
- [x] From M4: the UI path (textured triangle lists with scissor rectangles after post, at native
      resolution)

**pragma.engine**
- [x] `pragma_engine_ui` (DECISIONS #20, #21): `UiInput` from the frame's platform events
      (logical pixels, the window's scale factor and size), the UI frame at the end of
      `PreUpdate` with the game's `UiPanels`, `UiCapture` for the game's systems, `UiOutput` to the
      renderer's UI path through `UiBridge` (the assembly's `UiSink`)
- [x] Sandbox panels (DECISIONS #22): frame time and phase times from `RuntimeReport`, entity
      count, debug layer toggles, play / pause / step / time scale; the pointer over a panel is
      not the camera's
- [x] The scripted session on a real window (`sandbox --demo`, DECISIONS #23): captured through
      the renderer's offscreen mirror of the window; CI's `engine-e2-media` artifact (Win32 WARP,
      X11 and Wayland lavapipe: screenshots, MP4, GIF)

**Done when:** the sandbox shows its panels on a real window with DPI changes and resize handled.

## E3 — Editor shell

**pragma.component-runtime** (0.3.0, runtime PR #6, `44ad247`)
- [x] The reflection ADR (DECISIONS #7, runtime DECISIONS #50), then from M4: `TypeRegistry`
      with stable names, field enumeration and typed field access, a derive macro; transform and
      core types registered

**pragma.component-ui** (U5, from M7; ui PR #5)
- [x] Tree with lazy children (hierarchy), virtualized list (log), menu bar and context menu,
      property grid (`Inspect` over the registry), docking within a root (splits and tabs)
- [x] From M6: viewport nodes (a renderer texture inside the UI, with input forwarded)

**pragma.component-renderer** (slice R3, renderer PR #5, `5497e5e`)
- [x] From M3: views on textures (the viewport panel); the object-id target and
      asynchronous `pick(view, x, y)`; selection outlines

**pragma.component-editor** (its own roadmap: E-slice of M1; editor PRs #1, #2)
- [x] The editor model: selection, the command stack with undo / redo, play / pause / step
- [x] Panels: viewport, hierarchy, inspector, log, stats; the docked layout
- [x] Tools: the viewport camera, translate and rotate gizmos (hit testing on math types),
      picking through a narrow viewport contract the engine implements

**pragma.engine** (DECISIONS #24–#27)
- [x] `pragma_engine_editor`: the viewport contract over the renderer (render textures, picks
      through `RenderPicks`, outlines, overlay lines) and the editor's frame inside the UI frame
- [x] `pragma-editor`: the app with every integration module, the editor module, a default
      scene of named primitives under physics with every component in the type registry; the log
      of `tracing` events
- [x] The scripted, self-checking session (`pragma-editor --demo`): CI's `engine-e3-media`
      artifact on Win32 (WARP), X11 and Wayland (lavapipe)

**Done when:** an entity can be selected in the viewport or the hierarchy, moved with the gizmo,
edited in the inspector, and every change can be undone; the log shows `tracing` events. Met:
`pragma-editor --demo` does each of these on a real window and checks it.

## E4 — Editing and debugging

#### E4 merged dependency review (2026-12-17)

- [Changes since 8589c54](https://github.com/razedproduction/pragma.engine/compare/8589c54...codex/e4-0c).
  All four upstream PRs merged. Editor #6 moves from `722b506` to `8c2a6f5`
  and Input #4 from `c4e791b` to `d2aa477`. No public API or feature changes.
- Under decision #13, keep Runtime #8 `1b720d1` (Editor) and Platform #4
  `bde02f6` (Input bridge). Both are ancestors of main. Runtime `5e14c46`
  has the same tree. Platform `d46b0da` differs only in its lockfile and docs.
  The Linux winit tree already uses ab_glyph 0.2.33 with owned_ttf_parser
  0.25.3 as in Platform `6ce3194`. Only six git sources change in Cargo.lock.
  Each of the 54 pragma_* packages and pragma-editor resolves once.
- Windows passed fmt, strict all-target Clippy, all-feature workspace tests,
  docs with warnings denied, workspace audit (warnings), Rust 1.89 all-target
  tests and doctests, 120-frame clear, sandbox and editor runs, and release
  demos (275 sandbox and 494 editor frames). Builds used the locked graph.
  [PR #11 checks](https://github.com/razedproduction/pragma.engine/pull/11/checks)
  cover Linux builds and real X11 and Wayland windows.
- Local cargo-deny 0.20.2 reports only RUSTSEC-2026-0192 (unmaintained
  ttf-parser 0.25.1), reproduced on `8589c54`. No suppression. When can
  the Wayland dependency chain retire this parser?

#### E4 pin review (2026-12-17)

Range `d58dcce..HEAD` for this pin update. Pin runtime `1b720d1`, editor `722b506`, platform `bde02f6` and input `c4e791b` for E4.
No public API change in this update. Windows locked workspace tests, strict Clippy and audit passed without overrides. All 54 pragma packages resolve once. Cargo deny still reports RUSTSEC-2026-0192.
Linux and hosted CI pending. Recheck the revisions after upstream merges.

- [ ] runtime, from M4: scenes in the text encoding, save and load (no prefabs or migrations
      yet); snapshots for the play mode (state restored on stop)
- [ ] editor: add and remove components and entities, duplicate, reparent by drag and drop
- [x] Inspector values for derived `Mesh3d` round-trip as `pragma.ModelPart` and
      `pragma.Primitive`. Rebuild renderer ids after Open (DECISIONS #32, local integration
      with component patches pending the permanent pins).
- [ ] assets M1: a VFS over a directory, glTF meshes and PNG images, async loads with ids,
      hot reload notifications (runtime AS1)
- [ ] runtime, from M4: `FrameInput` recording and replay; the editor's timeline to scrub
      through recorded frames
- [ ] renderer, from M3: debug view modes (normals, overdraw, wireframe)
- [ ] `pragma-player`: the same app without the editor, loading a saved scene

### Debug layers performance (review record, 2026-12-16)

- Branch `codex/debug-layers-perf` from `main` (`15d3e54`). The fix belongs to the renderer:
  pragma.component-renderer branch `codex/debug-lines-perf` (`2c9b222`, `9847875`, docs
  `df26275`, from its `main` `5497e5e`). Neither branch is pushed. This branch keeps the renderer
  pin at `5497e5e`. Bump it to the renderer's merge commit once that lands on its `main`.
- Engine changes: the sandbox's `--layers all|none|grid,colliders,contacts,axes,default` and a
  frame-time summary at the end of `--frames` runs. It prints the mean, p50, p95, p99 and max
  of the real, CPU, `PostUpdate`, `Extract` and render-stage times after a 10 % warm-up. Samples
  are preallocated and recorded by an exclusive `First` step. `Extract` reuses its camera list
  instead of allocating one every frame. No public API change outside the sandbox binary.
- Reproduced on Windows, release, `sandbox --frames 1500 --no-vsync`, the default adapter.
  All layers ran at 192 fps (5.20 ms), no layers at 490 fps (2.04 ms). By layer: contacts
  4.76 ms, colliders 2.34 ms, grid 2.21 ms, axes 2.11 ms. Engine-side costs were small:
  `PostUpdate` (physics shapes) 0.03 ms, `Extract` 0.04 ms. The render stage grew by 3.1 ms.
  The contacts layer draws about 150 contact points as 96-segment spheres plus arrows: 14,700
  of 16,000 lines, 1 MB of ring a frame. The renderer then hashed that ring byte by byte for the
  capture hash (about 1.7 ms) and tessellated it slowly in `DebugLines::prepare` (1.15 ms).
  Temporary timers in the renderer measured both; they are not committed.
- Not the cause: the grid is a fullscreen pass with no CPU geometry. Colliders cost 0.3 ms on
  1,300 lines. `DebugDraw` keeps its memory and is bounded at 65,536 shapes. The two
  `RingGrew` warnings a run are one-time GPU ring growth past 1 MiB in each frame slot, with
  or without the fix. They are not steady-state growth.
- After the renderer fix (local `[patch]` onto the renderer branch, not committed), with
  interleaved before / after binaries, two runs each, mean real frame time: all layers
  5.20 → 2.49 ms (192 → 402 fps), p99 6.29 / 5.88 → 4.59 / 2.89 ms; no layers 2.04 → 1.81 ms; contacts
  4.76 → 2.34 ms; colliders 2.34 → 1.93 ms. The layers' cost drops from 3.16 to 0.68 ms.
  Debug builds gain little: render stage 47.8 → 41.2 ms with all layers, 7.7 ms without.
- Checks on Windows at the pinned renderer: fmt, workspace all-target / all-feature Clippy with
  warnings denied, workspace tests, docs, Rust 1.89 tests and doctests, the 120-frame debug
  sandbox smoke run, `tools/audit_workspace.py` (warnings only). `cargo deny` fails only on the
  inherited RUSTSEC-2026-0192 (`ttf-parser` 0.25.1 via winit), present on `main` too. Not run:
  Linux, WARP / lavapipe, the `--demo` media sessions, `pragma-editor`.
- Open questions: should the dev profile optimize the renderer and wgpu (`opt-level` for
  dependencies), given debug builds stay at about 15 fps with all layers? Should the physics
  contacts layer draw a cheaper marker than a sphere? A per-view size-based segment count in the
  renderer would also cut it, but it changes the image. `SceneCommands` is still a new batch
  every frame, so its debug queue grows from empty each frame.

### The E4 editor's play sessions and the debug-lines pins (review record, 2026-12-16)

- Branch `codex/renderer-debug-lines-pin` from `main` (`0fd3997`), not pushed: `17afbb0` (the
  pins, DECISIONS #29), then the play-session integration and these docs. The pins: renderer
  `0c6a5d8` (its `main` after PR #6), UI `52ec0f6` (head of ui PR #7), editor `9a28c17` (head of
  editor PR #5, on its E4 `main` `3489045`), runtime 0.4.0 `077aec1`. Both sibling PRs are still
  open: re-pin to their merge commits if the merges create new ones (a fast-forward keeps them).
- API: `PlatformRunner::with_input_filter` (new, additive); `pragma_engine_editor::runner_input`
  and `RunnerInput` (new). `EditorUiModule` inserts `RunnerInput`. No change to existing APIs.
- Behavior (DECISIONS #30): every frame gets the editor's control events of the previous frame's
  requests before `App::frame`. Before, a stop's pause arrived two frames after the restore and
  the simulation took one more fixed step from the restored scene (found by the new test).
  While a play session runs the runner records each frame; the timeline's replay gives the app
  the recorded control events and time steps, with live platform events kept.
- `pragma-editor --demo`: the reported failure ("three single steps ran 0 steps") did not
  reproduce at `17afbb0`: 21 of 22 runs passed. The failing run missed the pause click (29 steps
  instead of 3), a different symptom. Its cause is not found; the real OS cursor over the window
  is a candidate. With the integration, 6 of 6 runs passed. The scripted session is unchanged:
  it plays, pauses and steps without Stop, and none of the E4 changes (restore on stop, the
  history frozen while playing, the timeline) alter what it checks. Restore and replay are checked
  by a headless test (`stop_restores_the_scene_and_the_timeline_replays_the_session`) instead of
  the media session.
- Checks on Windows: fmt, workspace all-target / all-feature Clippy with warnings denied,
  workspace tests, docs, Rust 1.89 tests and doctests, `tools/audit_workspace.py` (warnings only),
  the 120-frame smoke runs of `clear`, `sandbox` and `pragma-editor`, `pragma-editor --demo` (6
  runs). `cargo deny` fails only on the inherited RUSTSEC-2026-0192 (`ttf-parser` via winit). Not
  run: Linux, WARP / lavapipe, the CI media artifacts.
- Sandbox at these pins, release, `--frames 1500 --no-vsync`, mean real frame time of two runs:
  all layers 2.442 / 2.438 ms (about 410 fps; p99 2.87 / 2.84 ms), no layers 1.801 / 1.801 ms
  (about 555 fps; p99 2.13 / 2.14 ms). Before the renderer fix: 5.20 ms (192 fps) and 2.04 ms
  (490 fps); with the fix through a local patch: 2.49 and 1.81 ms. The layers now cost about
  0.64 ms a frame.
- Gaps and open questions: the recording holds time and control events only, so a game's own
  input (platform events) is not replayed; the app's fixed-step accumulator is not part of the
  runtime's snapshot, so a replay may take one step more or less at its start (the test allows
  one). Should the runtime snapshot or reset it, and record input through its extras? The
  recording grows a `VecDeque` up to 36 000 frames and clones each frame's control events while a
  session runs (the editor library's cost). The demo's one missed click is unexplained. The
  E4 roadmap items stay open: scenes are saved and loaded only through the editor library, the
  restore and the timeline are not in the media session, and `pragma-player` does not exist.

### Assets M1 integration review (2026-12-16)

- [15d3e54 through c0c145d](https://github.com/razedproduction/pragma.engine/compare/15d3e54...c0c145d)
  adds the layer-1 project adapter, facade export, PlatformRunner input hook and sandbox
  project option. Assets d860444 is pinned from the published M1 branch. No edits to
  the runtime, renderer or editor pins. The app supplies its executor. Completed and
  failed requests enter the next FrameInput, with a Ready event for the render system.
- Windows debug check with Khronos BoxTextured and external BIN. Replaced CesiumLogoFlat.png
  with PNGSuite basn6a08.png immediately after the first upload log. Measured from just
  before the write using Unix milliseconds. Temporary logging at ScreenCapture::take
  was removed after measurement. Capture 4 shows the logo, capture 7 the gradient.
  Write 1797391733990, replacement command 1797391734173 (+183 ms), capture 7 readback
  1797391734527 (+537 ms). Initial command preparation took 263.2 us on frame 3,
  replacement 19.5 us on frame 6. 12 frames, 10 presented, none skipped, no faults
  or warnings. The original RGB conversion took 38.5 ms on the frame and now runs
  on the executor. A 150-frame interactive run after that change had zero skips,
  zero faults and one warning. Longer demo logs showed RingGrew warnings.
- A second experiment edited after readback 4. Replacement command arrived in 351 ms,
  but demo PNG writer backpressure delayed readback 12 to 3463 ms. No general
  one-second guarantee under capture load. Review whether to add a dedicated latency
  gate without the writer. This probe uses only the first primitive, fixed pose, UV0
  and an RGB8/RGBA8 base map. Should mesh conversion also move to the executor before
  supporting larger projects? Recording, scene persistence and cascades stay out of scope.
- Windows fmt, strict workspace Clippy, tests, docs, Rust 1.89 targets and doctests,
  workspace audit and the bare 120-frame sandbox smoke passed. cargo-deny failed on
  inherited RUSTSEC-2026-0192 (ttf-parser 0.25.1 via winit/sctk-adwaita). Baseline
  lock contains the same version. No advisory suppression. Native Linux, hosted CI,
  the full release capture matrix and editor demos were not verified.
- Rebased onto `b1627db` (E4 editor play sessions and the debug-lines pins). The commit
  links above name the pre-rebase commits; the rebased ones are `c6d02d9` and `85205aa`.
  `with_input` stays next to the new `with_input_filter` (#30) and runs before it, so a
  recording filter captures asset results and a replay replaces them. The pin moves to
  assets `f8ae29f` (assets ADR 13): neutral `ColorType` and `BitDepth`, so the adapter drops
  its `png` dependency, named material maps, and `Display` errors in the log.
- Windows checks on the rebased branch: fmt, strict workspace Clippy, tests, docs and the
  audit passed. Debug sandbox, BoxTextured from a project directory: the model on frame 3,
  the replaced PNG's upload command on frame 11, 255 ms after the write; 400 frames, none
  skipped, no faults, one render warning, 15 fps mean in debug with every debug layer.
  The pixel readback was not timed in this run. Native Linux and hosted CI unverified.

### E4 import step 0c review (2026-12-17)

- Range `59b6771..3834a59` after PR #10. Decision #31 changes
  `RenderHost::new` to take the world first. Mesh objects keep entity bits.
  Selection, outline groups and demo targets cross the boundary through scene ids.
  Stale hits are lost even when the same scene id has a new entity.
- Integration prerequisite: local Cargo patches from editor `2da622c` and runtime
  `1b720d1` archives. Platform stayed at `6a4c6b8`. The checked-in editor
  `9a28c17` and runtime `077aec1` lack these APIs. Re-pin after both merges
  and rerun without patches before merging this branch.
- Windows: fmt, strict all-target all-feature Clippy, workspace tests and doctests,
  rustdoc, Rust 1.89 all-target tests and doctests, workspace audit (warnings).
  Tests cover stale picks, selection after Stop and recorded timeline playback.
  Release sandbox ran 120 frames. Two isolated release editor demos passed every
  assertion over 497 frames each, including crate pick and hierarchy selection.
- Gaps: an interrupted debug demo kept the crate selected at the hierarchy shot.
  Why this happened remains open. No pixel comparison of the outline, Linux or
  hosted CI verification. Cargo deny still reports RUSTSEC-2026-0192 (ttf-parser).
  Recording scope and fixed-step tolerance remain as documented in #30.

### E4 import step 3 review (2026-12-17)

- Range `e83731c..52e5d50` on top of step 0c. Decision #32 replaces the
  sandbox-only Project and Ready API with assets::copy_model, models::hierarchy
  and models::Models. The editor adds --project and --import. ModelPart and
  Primitive are scene data. Mesh3d stays transient. Project mode moves the
  sandbox tower back five units to clear the model origin, including on Reset.
- Integration used external Cargo patches for runtime `1b720d1`, editor
  `50d9828` (includes step 2) and platform `bde02f6`. All 54 pragma_* package
  names resolved once. Re-pin after the component merges and rerun unpatched.
  Checked-in runtime `077aec1`, editor `9a28c17` and platform `6a4c6b8` lack
  required APIs. The permanent lock diff only updates workspace dependency edges.
- Windows passed fmt, strict all-target all-feature Clippy, workspace tests,
  warning-denied rustdoc, Rust 1.89 all targets and doctests, and the workspace
  audit (warnings, zero unsafe sites). Cargo deny failed on inherited
  RUSTSEC-2026-0192 (ttf-parser via winit). No suppression. Linux and hosted CI
  remain unverified.
- ScriptedPlatform exercised file drop, nested PNG staging, rollback, a translated
  parent with two parts, Save and Open with a fresh server, cube template undo
  and redo, model and image disappearance and recovery, name conflicts and New
  during import. The test drives the Create template through Instantiate.
- Two isolated release editor demos passed all checks over 497 frames each.
  One debug capture selected the ball but missed all three Step clicks after
  Pause (95 steps before and after). Both release runs reached 98. Why did the
  debug clicks fail? RingGrew warnings occurred during capture. Inspector labels
  overlapped some fields in the debug shot. Check panel layout upstream.
- Native runs included Box.glb, the ten-node chest (120 editor frames) and
  Khronos BoxTextured (360 editor frames). Replacing the project PNG issued
  replace_texture and editing the material delivered glTF generation 2.
  No pixel comparison. Bare release sandbox ran 120 frames. A debug sandbox
  chest run reported one render warning. After moving the tower the 17-frame
  preview showed the whole chest with zero warnings. No latency guarantee.
- Reload preserves authored hierarchy. Import again for structural changes.
  Should the editor expose a document generation so unrelated edits can safely
  coexist with an in-flight import? Mesh conversion still runs on the runner.

### The engine on native Vulkan (review record, 2026-12-24)

Branch `codex/engine-native-renderer` from `main` (`d156a98`), DECISIONS #39 and #40. Range:
`d156a98..codex/engine-native-renderer`, PR #13.

**What it does**

- Pins: rhi `9deafd4`, renderer `fc9af58`, ui `5af9723`, editor `09c9f8d` (the merge of editor
  PR #8). Math, runtime, platform and input stay. One revision of each.
- `RenderModule` and the `clear` example open windows with `Provider::Native`. Headless runs keep
  the null provider.
- A lost device is recovered inside the frame, with a bound of five tries.
- Fixed on the way, wrong on `main` too: what was recorded while the window was minimized (meshes,
  textures, objects, UI pages) never reached the renderer. The app kept running and overwrote each
  frame that was not drawn.
- While the window is out of sight, nothing of the world and the UI is recorded (DECISIONS #41,
  from the coordinator's review of `7cb150c`). Each frame added to a list that nobody read: for a
  covered window on `main` too, for a minimized one since the fix above. Reproduced: a sandbox
  covered for 27 s without vsync grew from 217 MB to 4.3 GB. Now it stays at 213.5 MB, the editor
  at 208.8 MB.
- `--size` and `--lose-device` in both programs, `tools/validated.py`, `[graph]` in `layers.toml`.

**API impact.** `RenderModuleError` (non-exhaustive) gains `Provider` and `DeviceLost`,
`RenderStats` gains `recoveries`, `RenderConfig` gains `with_device_loss_at` and `device_loss_at`.
Nothing is removed. A machine without a Vulkan 1.2 driver now fails at the start with a typed
error; on `main` it could run on Direct3D 12.

**Behaviour that changed without a compile error** (renderer `0c6a5d8..fc9af58`, rhi, ui)

- `Instance::new` still compiles and lists no native adapter: a call left behind ends in
  `NoAdapter`. None is left here.
- Objects smaller than one pixel are not drawn (`CullSettings::min_screen_size`), and each view
  culls by its own frustum. The counters of draws, instances and triangles add up what the views
  draw, so a captured run (with its mirror) shows about twice the numbers of a plain one.
- Of two surfaces at the same depth the last one drawn wins. It shows in single pixels of collider
  lines that lie on a face.
- A pick is answered a frame sooner. Many picks at once may wait for later frames, and picks under
  way when the device is lost are asked again.
- Removing a light or a camera no longer frees the id of a mesh instance.
- The surface takes the window's own size, and a resize may cost a skipped frame
  (`SkipReason::Resized`). `SkipReason::WindowGone` is new.
- Pipelines compile in the background (`pipeline_skips`, `pipeline_fallbacks`), devices with limits
  below the WebGPU defaults are accepted (`LimitsReduced`), and hashes of captures differ.
- The UI bridge must not be invalidated after a recovery: the renderer keeps its pages.

**Checks** (Linux, lavapipe, Rust 1.99.0)

- Format, Clippy, rustdoc, 80 tests and doctests, Rust 1.89 all targets and doctests, the audit and
  cargo-deny pass. The task named 1.88: the workspace asks for 1.89 since E1, for the dependencies
  of physics (#19), and 1.88 refuses it, on `main` too.
- New tests on the null device: the order of present modes, recovery inside the frame, a device that
  stays lost, a driver that returns later, an outdated and a zero-sized surface, recording while
  suspended (renderer and UI). With the behaviour taken out, the tests of the recovery in the frame,
  of the lasting loss and of the suspended recording fail.
- A window out of sight, suspended with both policies, covered and without a size: with a moving
  object and a moving camera 300 frames record nothing, and the first frame drawn again sends as
  much after 300 as after 5. The object is at its last place, one despawned meanwhile (with its
  mesh) is gone, one spawned is there. Picks wait no longer than their tickets. Each part taken out
  fails its test.
- `clear`, sandbox and editor on X11 (Xvfb) and Wayland (headless weston), with a device lost in
  frame 60, and both scripted sessions on both, also at 1920×1080 on X11: no message of the
  validation layer with synchronization validation, no fault.
- By synthetic input on X11 with a window manager, validated: a resize, twenty resizes in a second,
  minimize and restore, four times, covered by another window and uncovered, Alt+F4. On `7cb150c`
  also a pick and a pick on nothing in the viewport and typing in the inspector.
- Pictures of the sessions against `main`, times masked. Sandbox: at most 14 pixels of a frame
  differ, those of collider lines lying on faces. Editor: at most 48 pixels by 1/255 in the
  sampled frames, except three frames in which the inspector appears one frame sooner, with the pick.
  A session that loses its device in the middle gives the same pictures as one that does not, and
  so do the sessions before and after #41. Two runs may also differ by one frame at a resize: the X
  server chooses when to deliver it.
- Frame times at 1920×1080 on lavapipe (4 cores), mean of the real time, two runs each of 110
  frames, at `7cb150c`. All layers: 44.8 and 44.2 ms on `main`, 43.9 and 44.5 ms here. No layers: 32.2 and 34.1 ms
  on `main`, 31.7 and 31.6 ms here. The same within the spread. The frame that recovers takes about
  0.5 s.
- `Cargo.lock` holds no wgpu. naga 30.0.1 comes from `pragma_rhi` and `pragma_rhi_vk`, which check
  SPIR-V with it whatever the provider.

**On Windows 10 with a GTX 650** (driver 475.14, `6bacde4` against `main` `d156a98`, 2026-12-25;
release without LTO)

- Both scripted sessions at 1920×1080: 0 faults, every check of the editor's session passed.
- With the validation layer, synchronization validation and a device lost in frame 100: no message,
  one recovery in each program. The sandbox's longest frame took 394 ms.
- Frame times of the sandbox at 1920×1080, mean of the real time, two runs each of 540 frames. All
  layers: 4.15 and 3.74 ms on `main`, 3.54 and 3.50 ms here. No layers: 2.74 and 2.71 ms on `main`,
  2.17 and 2.22 ms here.
- Private memory: constant over 8 s minimized, sandbox and editor. After 200 resizes in a row and
  4 s of rest the sandbox holds 120 MB, 408 MB on `main`; it does not grow from one 40 to the next.
- Pictures against `main`: single pixels of lines that lie on faces or on the ground, besides the
  measured times and the log.
- By hand, by the owner, with the list below: in order, except for the black area under Gaps.
- The first run of the new workflow on GitHub (PR #13): every job passed.

**Gaps**

- The hosted Windows runners have no Vulkan driver, so CI no longer opens a window on Win32.
- While the border of a window is held on Windows, no frame runs: the area it grows by is black and
  the old picture stands shifted until the button is let go. From the code: the system's own loop
  runs inside winit's `pump_app_events`, and the platform revision is the same on `main`; `main`
  was not looked at for it. The change belongs to pragma.component-platform first, then to the runner.
- The real loss of a device (a driver reset) was not seen, only `simulate_device_loss`. The known
  renderer bug (UI page commands lost when the device dies during their upload) was not met.
- A lost window surface under a living window is not replaced. Nothing here could produce one.
- Found and left to their owners, the same on `main`: the inspector's section headers overlap the
  rows above them, and Enter in the inspector's name field does not rename the entity (select the
  crate, click the upper name field, type, press Enter: the hierarchy keeps `Crate`, history 0).

**Open questions, with proposals**

- What should the programs do when recovery gives up? Now the window stands still with a fault
  each frame. Proposal: the editor saves the scene to a side file and ends with the error, the
  sandbox ends at once.
- Should the module replace a lost surface? Proposal: yes, from the handles of `MainWindow`, once
  the renderer reports `WindowGone` for a window that is still open.
- A covered window that is not minimized runs frames as fast as it can, because nothing waits for a
  present (also on `main`). Proposal: the runner sleeps in the platform for it as it does for a
  minimized one, but shorter, so that the simulation keeps its pace.
- `render` returns a new report each frame, which allocates (also on `main`). Proposal: use the
  renderer's `render_into` with a kept report, as a separate change.
- The programs exit with success after module faults, so CI reads their last line. Proposal: exit
  with a failure when a `--frames` or `--demo` run had faults.
- The present mode is not chosen again if a recovery lands on another adapter. Proposal: leave it
  until a machine with two adapters shows a need.

**On a Windows PC with a GTX 650** (PowerShell, in a clone of this repository, with Python 3 and,
for step 4, the Vulkan SDK). The runs and the list take about ten minutes; the two builds come first
and need nobody. The total of 20 minutes depends on them and was not measured on that machine.

1. Build both without LTO. `main` has no `--size`, so its two window sizes are edited:

   ```powershell
   git fetch origin
   git worktree add --detach ..\engine-main origin/main
   git worktree add --detach ..\engine-native origin/codex/engine-native-renderer
   $env:CARGO_PROFILE_RELEASE_LTO = "off"; $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16"
   cd ..\engine-main
   foreach ($f in "crates\sandbox\src\main.rs", "crates\pragma-editor\src\main.rs") {
     (Get-Content $f -Encoding UTF8) -replace "width: 1280\.0", "width: 1920.0" -replace "height: (720|800)\.0", "height: 1080.0" | Set-Content $f -Encoding UTF8
   }
   cargo build --release -p sandbox -p pragma-editor
   cd ..\engine-native
   cargo build --release -p sandbox -p pragma-editor
   ```

2. The scripted sessions at 1920×1080. The last lines are `0 faults` and, for the editor,
   `every check of the session passed`; the pictures are in `target\hd\*\shots`:

   ```powershell
   .\target\release\sandbox.exe --size 1920x1080 --demo target\hd\sandbox
   .\target\release\pragma-editor.exe --size 1920x1080 --project target\hd\project --demo target\hd\editor
   ```

3. Frame times against `main`, in turns; the `real` and `render` lines count:

   ```powershell
   foreach ($run in 1, 2) { foreach ($layers in "all", "none") {
     "main, $layers"; ..\engine-main\target\release\sandbox.exe --frames 1500 --no-vsync --layers $layers | Select-String " real| render |fps"
     "native, $layers"; .\target\release\sandbox.exe --frames 1500 --no-vsync --layers $layers --size 1920x1080 | Select-String " real| render |fps"
   } }
   ```

4. Validation, with a lost device on the way. Each ends with `no message with synchronization
   validation`:

   ```powershell
   python tools\validated.py --expect ", 0 faults" --expect " 1 devices recovered" -- .\target\release\sandbox.exe --size 1920x1080 --frames 300 --lose-device 100
   python tools\validated.py --expect ", 0 faults" --expect " 1 devices recovered" -- .\target\release\pragma-editor.exe --size 1920x1080 --project target\hd\project --frames 300 --lose-device 100
   ```

5. By hand, first in the editor, then the first three points in the sandbox:

   ```powershell
   .\target\release\pragma-editor.exe --project target\hd\project
   .\target\release\sandbox.exe
   ```

   - Drag a corner of the window for some seconds, maximize, restore: no black or stretched picture
     stays, and the panels follow.
   - Minimize for ten seconds, restore: the picture is back at once and nothing jumps. In the
     sandbox the bodies go on from where they were.
   - Cover the window with another one for ten seconds and uncover it.
   - Click the crate in the viewport: outline and inspector. Click the ground's far edge or the
     sky: the selection changes or clears. Drag a gizmo arrow, Ctrl+Z.
   - Type into the name field of the inspector, also with a Cyrillic layout.
   - Play, minimize while it plays, restore, Stop: the scene is as before Play.
   - Close with the cross while it plays: the last line says `0 faults, closed cleanly`.

6. Clean up: `git worktree remove --force ..\engine-main`, then the same for `..\engine-native`.

### Vulkan only, with pragma_rhi 2.0.0 (review record, 2026-12-25)

Branch `codex/engine-vulkan-only` from `main` (`530187f`), DECISIONS #42.

**What it does.** The pins move together: rhi `99f00d2` (2.0.0), renderer `6bd7baa`, ui `a8fb421`,
editor `1e8e45f` (the merge of editor PR #9), `pragma_ecs` 1.1.1. `[graph]` in `layers.toml` forbids
the rest of what wgpu brought. No code changes besides one comment.

**API impact.** None of the engine's own. A program that names `pragma_rhi` moves its pin along.

**Behaviour that changes without a compile error**

- `Instance::new` opens a GPU by default again. The engine uses `try_new` for windows and
  `InstanceDescriptor::null()` for headless runs, so nothing changes here.
- The known renderer bug in the record above (UI page commands lost when the device dies during
  their upload) is fixed in the renderer.

**Checks** (Windows 10, Rust 1.99.0): format, Clippy, rustdoc, 80 tests and doctests, Rust 1.89 all
targets and doctests, and the audit pass. In cargo-deny bans, licenses and sources pass.

**On Windows 10 with a GTX 650** (driver 475.14, 1920×1080, `037ed68` against `main`)

- Both scripted sessions: 0 faults, every check of the editor's session passed. All 23 stills and
  every 40th frame of the videos were compared by pixel: only the measured times in the panels
  and, in the first frame, the mouse pointer differ.
- With the validation layer, synchronization validation and a device lost in frame 100: no message,
  one recovery in each program.
- Frame times of the sandbox as it ships (thin LTO), mean of the real time, three runs each in
  turns. All layers: 3.11 to 3.17 ms on `main`, 3.10 to 3.19 ms here. No layers: 2.13 to 2.21 ms on
  `main`, 2.17 to 2.21 ms here. The same within the spread.
- Private memory: constant over 8 s minimized, sandbox 115 MB, editor 102 MB. After 200 resizes and
  4 s of rest the sandbox holds 120 MB, as `main` does.

**Gaps**

- cargo-deny 0.20.2 on the local machine reports RUSTSEC-2026-0192: `ttf-parser` is unmaintained, no
  vulnerability. It comes through winit's Wayland title bar (`pragma_platform`) and is reported for
  `main` too. The way out belongs to pragma.component-platform.
- Without LTO the sandbox's `render` stage takes about 0.13 ms more than before. About a third of it
  is `ByteWriter` in `pragma_renderer_core`, whose methods are no longer inlined across crates: to
  be marked `#[inline]` with the next renderer change. The rest was not traced.
- The window was resized and minimized by a script, not by hand.

## Deferred

Not needed for the editor and kept in the components' own order: runtime M2 (supervisor beyond
catching panics), M5 (settings, pacing); renderer clustered lighting, PBR tiers, shadows, 2D
lighting, effects; UI PSS, animation, accessibility, localization, bidi; audio, AI, animation;
the character and vehicle plugins; physics M1 and beyond (they continue in parallel).

## First after the components: an assembly that is open (2026-12-30)

An outside review of the code found three places where the assembly decides for the developer, against the
principle (DECISIONS #43). They were checked in the code and are right; nothing was measured. The owner puts this
before all other work on the engine: the more is built on the assembly, the dearer the change.

- [ ] **Own rendering through the public API.** `create()` of `pragma_engine_renderer` has a fixed list (`Scene3d`,
      `SelectionOutline`, `DebugLines`, `UiRenderer`), and what is sent to the renderer expects `Scene3d`. A program gives its
      own list of `RenderFeature`s, may leave out or replace each of them, and may send its own data. After a lost device
      its features come back like ours.
- [ ] **The settings of the renderer are open.** `RenderConfig` has only the backend, vsync, the capture and the loss of a
      device for tests. A program sets the level of quality and each setting of the renderer, at the start and at run time;
      what cannot be had is an error that says what is missing, never another level in silence.
- [ ] **Modules by choice.** `pragma_engine` always needs physics, input, the platform, the renderer, assets and UI, and
      `modules()` adds nearly all of them. They become Cargo features and a set that a program can take apart; the full set stays the
      ready choice, and the editor uses it.
- [ ] **Five builds in CI**, so that the freedom does not get lost again:

| Build | It is right when |
|---|---|
| least | the runtime runs an empty loop without a window, physics and a renderer |
| server | ECS and physics simulate without UI, Vulkan and a window |
| compute | a compute shader gives a checked result without a scene |
| 2D game | window, input and drawing work without 3D physics and `Scene3d` |
| 3D game | a feature of the program takes the place of `Scene3d` through the public API; the editor is not in the build |

- [ ] **Cost of what does not change.** Each frame `extract` goes over all meshes and looks each up in a `BTreeMap`, also
      where nothing moved, though only changes are sent. The physics module gathers all bodies in each step in the same way.
      Measure first: 100 000 objects, and a million as a test of strength, with 0 %, 1 % and 100 % of them moving; median
      and 95th percentile of each part. The goal is a cost that follows what changes, not what is there. Limits for
      regressions come after repeated runs.

- [ ] **Slanted objects.** `large()` in `extract.rs` splits the matrix of the world into a place, a turn and a scale. Of a child that is
      turned under a parent with an uneven scale the shape is wrong then, and nothing says so. The renderer gets a way to take the whole matrix first (its M6a);
      then the engine passes it on. Physics says in an error or a warning which shapes it cannot take so.
- [ ] **Large worlds.** `GlobalTransform` is `f32`: 1000 km from the origin its step is 6 cm, and the `f64` of the renderer cannot bring that
      back. The direction is places in `f64` in the runtime (its DECISIONS #55, M3), measured first; the engine passes them
      on to the renderer and physics. Test: a movement of 1 cm at the origin and 1000 km away looks the same.
- [ ] **A budget in bytes for `ScreenCapture`.** It keeps up to 8 frames that nobody took: 253 MiB at 3840 by 2160. The program sets the budget;
      what is over it is dropped, the oldest first as now, and counted.

For each build the tree of dependencies, the time of a clean build, the size of the program, its start and its memory are
written down before the first change, with the versions and the machine.

## Decided for after the components (2026-12-25)

The owner's decisions; no stage is assigned yet. The components come first.

- **A lamp and its glass together**: one source for color and state of a light and of the emission of its fixture.
- **Lamps by the time of day**: a light marked for the night is switched with the sun, not all in the same
  frame. Needs a time of day in the engine, which also drives the renderer's sky.
- **Photo mode**: free camera, exposure, depth of field, pictures larger than the screen. Needs depth of
  field and tiled pictures from the renderer, and a panel of the editor.
- **Files watched for hot reload** of shaders, materials and textures; the renderer compiles in the background.
- **Prefabs** come with the runtime (M4b) and the editor (M3); this repository reads and writes their files.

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
