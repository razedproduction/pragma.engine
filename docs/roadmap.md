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

### E4 scene lifecycle review (2026-12-18)

- Range be0e39f..66876f1, tests only. GitHub compared the PR head with merged
  main 7467e43 (zero changed files). Local fetch failed on DNS. Rebase before handoff
  to main. No API, dependency, unsafe or baseline changes.
- The dropped-model test starts a new document, imports two parts, creates a
  cube, edits translation and saves. A second App with fresh platform, world
  and project opens it. Compare serialized scenes on open and after Stop,
  resolve the edited SceneId, check separate material handles and count ten
  paused single steps. Undo, redo and asset recovery still run afterward.
- Passed offline on Windows: fmt, workspace Clippy, all-feature workspace
  tests and docs, final editor tests, 1.89 all-target tests and doctests,
  workspace audit (warnings). Offline deny flags inherited unmaintained
  ttf-parser. Existing debug binary passed a 30-frame smoke run. Both
  debug and release window demos passed 497 frames including three steps.
- Open: can intermittent missed clicks be reproduced manually? The full
  lifecycle uses scripted input and null rendering. Native file dialogs,
  reopening across OS processes and rendered material fidelity remain
  unverified. Distinct handles alone do not prove texture correctness.

### Choreia M3 headless review (2026-12-18)

- Range from the M2 test workspace on `4b19c93` to M3 (#36). No assembly API,
  application pin or unsafe budget changes. The test uses the sibling
  Animation 0.3.0 and Assets working trees.
- Run `cargo test --locked --manifest-path tests/choreia/Cargo.toml`.
  All three tests passed on 1.99 and 1.89. The new one loads `leg.gltf`
  through Assets, drives `placement.json` and casts into Physis at `3ac070a`.
  The ankle stayed on the collider at (0.25, −0.15, 0) m while the entity
  moved to x = 0.5 m. The next contact reached x = 1.25 m after lift-off.
- Windows checks passed for fmt, Clippy, workspace tests and docs, 1.89
  all-target and doc tests, audit and the 120-frame clear, sandbox and
  editor runs. The test workspace passed cargo-deny. The main graph still
  reports unmaintained `ttf-parser` 0.25.1 (RUSTSEC-2026-0192).
- The follow-up below covers the visual check with a local renderer.

### Choreia M1–M3 GPU review (2026-12-18)

- From the local M3 tests on `4b19c93` to #37 on `codex/e4-scene-lifecycle`.
  [Reproduction and frames](../tests/choreia/README.md). Only the integration
  workspace uses Renderer `8a0d112` over E4. The application still pins
  `0c6a5d8`. No application API, workspace lockfile or unsafe budget changes.
- [x] Inspected the walk, run, half blend and entity displacement on a skinned mesh.
- [x] Inspected the marker transition, loop boundary and subsequent stride.
- [x] Inspected a planted sole against the Physis deck as the actor moved, then lift-off.
- All six character tests passed on Windows with Vulkan. The local workspace
  passed fmt, Clippy, docs, doctests, 1.89 headless tests and cargo-deny.
  The main workspace passed fmt, Clippy, tests, docs, 1.89 all targets and
  doctests, audit and the 120-frame clear, sandbox and editor smoke runs.
  Main cargo-deny still flags `ttf-parser` 0.25.1 (RUSTSEC-2026-0192).
- Keep application integration open until the components and the UI and
  editor chain can share published revisions. The test uses an offscreen
  surface. It does not add character playback to the editor.

### Choreia M4 review (2026-12-18)

- From the accepted GPU snapshot `ae1b72a` to local `codex/choreia-m4`
  (#38). Changes stay in the local test workspace, its eight reviewed
  frames and documentation. No application API, lockfile or pin changes.
- [x] Checked the packed clips and mirrored stride on the GPU. Transferred
  a marked contact between different proportions under a frame budget.
  The root moved 0.5 m during the hold. Peak slip was below 1 µm.
  [Commands, measurements and frames](../tests/choreia/README.md#m4-review).
- Five headless tests and one doc test passed on Rust 1.99 and 1.89.
  All eight character tests passed with Renderer `8a0d112` on Vulkan,
  GTX 650. Reviewed all eight M4 frames. All 26 PNGs reproduced exactly.
  The GPU reference had zero pixels outside tolerance in all five modes.
  Local fmt, strict Clippy, docs and cargo-deny passed.
- The main workspace passed fmt, strict Clippy, tests, docs, 1.89
  all-target and doc tests, audit and the three 120-frame smoke runs.
  The sandbox and editor release demos ended with zero faults. Their
  four and two render warnings respectively were upload ring growth.
  Main cargo-deny still reports RUSTSEC-2026-0192. Application integration
  awaits common pins. Renderer `0c6a5d8` still lacks GPU skinning.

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
