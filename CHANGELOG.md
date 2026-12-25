# Changelog

The format is [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versioning is [SemVer](https://semver.org/).

## [Unreleased]

### Changed

- **Breaking:** the engine draws through the native Vulkan provider of `pragma_rhi` and needs a
  Vulkan 1.2 driver. wgpu and with it Direct3D 12 are gone from the tree (DECISIONS #39).
  `RenderModuleError` gains `Provider` and `DeviceLost`, `RenderStats` gains `recoveries`.
- Pins: rhi `99f00d2` (2.0.0, which has no wgpu at all), renderer `6bd7baa`, ui `a8fb421`, editor
  `1e8e45f`, and `pragma_ecs` 1.1.1 (DECISIONS #42). With the renderer: objects smaller than a
  pixel and objects outside a camera's view are not drawn, and the draw counters count what each
  view draws.
- Without vsync the first of `Mailbox`, `Immediate` and `Fifo` that the surface supports is used.
- CI runs the windows on lavapipe under the Vulkan validation layer, with a lost device in between.
  The WARP runs on Windows are gone; `tools/audit_workspace.py` checks `[graph]` in `layers.toml`.

- Update E4 to merged Editor `8c2a6f5` and Input `d2aa477`, retaining their Runtime
  `1b720d1` and Platform `bde02f6` pins.

- The sandbox now renders the selected glTF hierarchy with optional base color maps.
  The shared `pragma_engine::models::Models` replaces the single-part
  `pragma_engine_assets::Project` and `Ready` adapter.
- The editor viewport and demo use persistent scene ids. Pass the scene world as the
  first argument to `RenderHost::new`. Delayed picks of deleted entities are discarded.

### Fixed

- UI pages (glyphs, icons) that were being uploaded when the GPU device was lost stayed missing or
  old after the recovery (fixed in the renderer).
- An object or a light that waited for room on a small device appears as soon as a place is freed
  (fixed in the renderer).
- Meshes, textures and objects recorded while the window was minimized were lost: they now reach the
  renderer after the restore. UI events of that time are kept too.
- The memory of a program with a covered window grew without a bound. While the window is covered or
  minimized, the state of the world is not recorded and the UI runs no frame (DECISIONS #41).

### Added

- Recovery from a lost GPU device: the engine rebuilds it and draws the same frame again, tries at
  most five times, and then reports `RenderModuleError::DeviceLost` (DECISIONS #40).
  `RenderConfig::with_device_loss_at` and `--lose-device N` lose it on purpose.
- `--size WIDTHxHEIGHT` in `sandbox` and `pragma-editor`.
- `tools/validated.py`: a command under the Vulkan validation layer, failing on any message.
- Editor projects, File → Import, file drops and startup import for static glTF and GLB.
  The Create menu offers four editable shapes. Saved scenes rebuild meshes from reflected
  primitive settings and model references. Model and PNG changes refresh the renderer.
- Optional sandbox glTF project with asynchronous loading and PNG replacement through frame input. Assets pinned at the M1 review head `f8ae29f`.

- The repository: README, DECISIONS #1–#12, the editor-first roadmap across the pragma
  repositories (stages E0–E4).
- M0 workspace: `pragma_engine_core` (`EngineError`, re-exports of `pragma_core` and
  `pragma_ecs`) and the `pragma_engine` facade; the pinned toolchain 1.99.0, MSRV 1.88, strict
  lints; `deny.toml`, `layers.toml` and `tools/audit_workspace.py` from the siblings.
- CI on Windows and Linux: fmt, clippy, test, doc, MSRV, cargo-deny, the purity and layers audit;
  Dependabot for GitHub Actions; issue and PR templates.
- E0: the `clear` example — a pragma_platform window cleared through pragma_rhi every frame,
  resize, minimize and DPI changes handled; run in CI on Win32 (WARP), X11 under Xvfb and Wayland
  under headless weston (lavapipe).
- The first unpublished sibling, pragma_platform, pinned by `rev` (DECISIONS #11); the siblings are
  public, so CI fetches them without a token (DECISIONS #12).

- E1, the sandbox (DECISIONS #13–#18):
  - `pragma_engine_core`: `DebugDraw` with 32 layers (`DebugLayer`, `DebugLayers`, `DebugShape`,
    `DebugColor`, `DebugGrid`) and the main window's shared types (`MainWindow`, `WindowState`,
    `WindowRequests`, `register_platform_events`); `EngineError` gains `Runtime`, `Platform` and
    `Unavailable`.
  - `pragma_engine_platform`: `PlatformModule` and `PlatformRunner`, the runner of the main thread
    (platform events and control events into `FrameInput`, cursor grab, close, suspend / resume
    on minimize / restore).
  - `pragma_engine_input`: `InputModule`, pragma_input's `Input` as a resource updated in
    `PreUpdate`, released on focus loss.
  - `pragma_engine_renderer`: `RenderModule` (window or null backend), `Mesh3d`, `Camera3d`,
    `RenderAssets`, `RenderStats`; change-only extract into `SceneCommands`, `DebugDraw` through the
    renderer's debug shapes in the same frame.
  - `pragma_engine_physics`: `PhysicsModule` over Physis, `RigidBody`, `Collider`, `PhysicsWorld`,
    `PhysicsStats`; one step per `FixedUpdate`, pose writeback, collider and contact drawing.
  - `pragma_engine::modules` assembles them with the runtime's `TransformModule`.
  - The `sandbox` binary: primitives in code, falling boxes, a fly / orbit camera, pause, single
    step, time scale, debug layer toggles; its smoke run (`--frames 120`) in CI on Win32 (WARP),
    X11 and Wayland (lavapipe).

- E2, the first UI (DECISIONS #20–#23):
  - `pragma_engine_ui`: `UiModule` — `UiInput` from the frame's platform events (logical
    pixels, scale factor and resize followed), one immediate UI frame at the end of `PreUpdate`
    with the modules' `UiPanels`, `UiCapture` (the input the UI took) and `UiStats`, the output to
    the renderer's UI path through pragma_ui_renderer's `UiBridge` into a `UiSink`;
    `OverlayWidgets` (`overlay`, `floating` windows at an `Anchor`); `UiModuleError`.
  - `pragma_engine_renderer`: the UI path (`UiRenderer`) in every app; `RenderConfig::with_capture`,
    an offscreen mirror of the window read back through `ScreenCapture` (`CapturedFrame`);
    `RenderAssets::capture_surface`.
  - `pragma_engine_platform`: `PlatformRunner::with_script`, synthetic events after each pump.
  - `pragma_engine::modules` adds the UI module with `pragma_engine::ui_sink`; the prelude has the
    UI's names.
  - The sandbox's debug panels: frame and phase times, counters, debug layer toggles, play /
    pause / step / reset / time scale, camera mode; the pointer over a panel is not the camera's.
    `--demo DIR`: a scripted session on a real window captured to PNG; CI's `engine-e2-media`
    artifact with screenshots, an MP4 and a GIF on Win32 (WARP), X11 and Wayland (lavapipe).

- E3, the editor shell (DECISIONS #24–#27):
  - `pragma_engine_editor` (layer 2): `RenderHost`, the editor's `ViewportHost` over the renderer
    (a render texture and a camera with object ids per viewport, overlay lines as debug lines,
    the selection as outlines, picks through `RenderPicks`), `ViewportHosts`, and
    `EditorUiModule`, the editor's frame inside the UI frame (input, viewport, panels, control
    events).
  - `pragma_engine_renderer`: `RenderPicks` (`PickTicket`, `PickState`, `PICK_TIMEOUT`), the
    renderer's asynchronous picks for the world; `SelectionOutline` in every renderer; every mesh
    instance's object is its entity (`Entity::to_bits`).
  - `pragma_engine_ui`: `UiExternals` (renderer textures behind the UI's external textures, such
    as the editor's scene view) and `UiFrameInput` (the UI frame's events for panels that route
    input themselves).
  - `pragma_engine_physics`: `RigidBody`, `BodyKind`, `Collider`, `ColliderShape` derive the
    runtime's `Reflect` (stable names `pragma.*`, ranges) and are registered by the module.
  - The `pragma-editor` binary: the engine's modules, the editor, a default scene of named
    primitives under physics with a small hierarchy, the log of `tracing` events in the editor
    and on stderr; `--frames N` (the CI smoke run) and `--demo DIR`, a scripted, self-checking
    session on a real window; CI's `engine-e3-media` artifact with screenshots, an MP4 and a GIF
    of it and of the sandbox on Win32 (WARP), X11 and Wayland (lavapipe).

- The sandbox's measurements of debug layers (docs/roadmap.md, E4, "Debug layers performance"):
  `--layers all|none|grid,colliders,contacts,axes,default` chooses the layers shown at the start,
  and a `--frames N` run ends with the mean, p50, p95, p99 and maximum of the real, CPU,
  `PostUpdate`, `Extract` and render-stage times after a warm-up, the fps and the most debug
  lines of a frame (samples preallocated for the run, recorded by an exclusive `First` step).

- The E4 editor's play sessions in the engine (DECISIONS #30):
  - `pragma_engine_platform`: `PlatformRunner::with_input_filter`, called with the app and the
    frame's filled `FrameInput` right before `App::frame`.
  - `pragma_engine_editor`: `runner_input` and its `RunnerInput` resource. Each frame gets the
    editor's control events of the previous frame's requests (a stop's pause reaches the frame
    right after the restore, which used to take one more fixed step from the restored world), is
    recorded while a play session runs (`Editor::record_input`) and, while the timeline replays,
    takes the recorded frame's time step and control events (`Editor::next_replay_input`) with the
    live platform events kept.
  - `pragma-editor` installs the filter in its normal run, its `--demo` session and its tests; a
    headless test plays, stops (the scene is restored), replays the recording on the timeline and
    checks the steps.

### Changed

- The renderer moves to its `main` after PR #6 (`0c6a5d8`, cheaper and bounded debug lines), the UI
  to the head of ui PR #7 (`52ec0f6`), the editor to the head of editor PR #5 (`9a28c17`, its E4
  main) and the runtime to 0.4.0 (`077aec1`, the revision the editor pins) (DECISIONS #29); the
  engine adopts the editor's play sessions with them (DECISIONS #30).
- The renderer's `Extract` keeps its list of cameras between frames instead of allocating it
  every frame.

- The runtime moves to 0.3.0 (reflection, runtime PR #6, `44ad247`), the renderer to its `main`
  after slice R3 (`5497e5e`), the UI to its U5 merge; pragma.component-editor joins the tree,
  allowed in `deny.toml` (DECISIONS #24).
- pragma_renderer moves to its `main` after slice R2 (`179e091`) with the `2d` feature; the
  camera extract is shared by the window and its capture mirror.
- `deny.toml` allows pragma.component-ui and the OFL-1.1 license of its bundled font.
- `pragma_ecs` 1.1.0 (manual event update for the runtime, ecs E1).
- `pragma_platform` pinned to its `main` (`6a4c6b8`), the revision pragma_input's bridge pins, so
  the tree has one platform (DECISIONS #13).
- MSRV 1.89 (was 1.88): Physis's `nalgebra` 0.35 and `wide` need it; `wide` is held at 1.7.0, the
  last release on 1.89 (DECISIONS #19).
- CI's window job may take 45 minutes (the sandbox builds the renderer and the physics).
