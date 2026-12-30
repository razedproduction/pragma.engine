<p align="center">
  <img src="docs/assets/logo.png" alt="pragma" width="160">
</p>

# pragma.engine

**pragma.engine** assembles the pragma ecosystem into an engine: an application built from the
runtime, the components and the editor, shipped as two programs:

- **`pragma-editor`**: the runtime with every integration module and the editor on top;
- **`pragma-player`**: the same application without the editor, for running a game.

It is the only repository that knows about all the components at once. Each component, the
runtime and the editor stay libraries that never depend on this repository (DECISIONS #1).

## Principle

pragma has to be **flexible, reliable, and as fast as possible in all scenarios** (DECISIONS #43).
This stands above single features and holds for the engine and every component.

Our tools do not tie your hands. We give you a hammer and chisels, and if your project needs a
pickaxe, you can join them into one: the parts are small, work alone, and fit together.

- **Flexible.** Whatever comes with the engine is a ready choice, not a duty. You can leave it out or
  replace it through the public API. You choose the look, the target hardware and the quality of your
  project, and the engine never lowers a chosen setting silently.
- **Reliable.** An error or a change of settings while the game runs does not hang the computer or
  leave a broken state. An error says what is missing.
- **Fast in all scenarios.** 2D and 3D, tiny and enormous worlds. What does not fit because of a fault
  or waste of the engine is a bug of the engine.

## Editor projects and static models

Run `cargo run -p pragma-editor -- --project ./project`. The directory defaults to
`./project`. Drop a glTF file onto the window, use File → Import… or add
`--import PATH/BoxTextured.gltf` at startup. The executor copies the model and its
external buffers and PNGs into a new directory under `assets/`. A repeat import gets
a numeric suffix. Check the log for failures. Editing or replacing the document
during import can cancel insertion. The copied files remain in the project.

Use Create for cubes, spheres, planes and capsules. Size means side length for cubes
and planes, radius for spheres and capsules. Half height controls the capsule segment.
File → Save As writes the scene at the chosen path. Reopen it with the same project
root. The inspector stores primitive settings and model paths with mesh and primitive
indices. Moving the project as a unit preserves those references.

For a reload check, import Khronos BoxTextured with BoxTextured0.bin and
CesiumLogoFlat.png alongside it. Replace the **project copy** of the PNG with another
RGB8 or RGBA8 file. The editor logs a new texture generation. Editing the copied
glTF refreshes mesh and material data for existing references. Import again to
change the hierarchy. A missing model or required map hides affected parts until
the file returns. Embedded textures, data URIs, sparse accessors and skins are outside M1.

The sandbox reads the original files directly. Run
`cargo run -p sandbox -- --project PATH/BoxTextured.gltf --frames 150` to exercise the
same node, material and mesh conversion without making an editor project.

## Status

**E3: the editor shell.** `pragma-editor` runs the runtime with the platform, input, renderer,
physics and UI integration modules, pragma.component-editor's editor and the engine's side of its
viewport contract (`pragma_engine_editor`): a docked UI with the hierarchy, the scene view (a
render texture of the renderer), the inspector over the runtime's type registry, the log of
`tracing` events and the frame stats; selection in the viewport (the renderer's asynchronous
pick, an outline) or in the hierarchy, translate and rotate gizmos, field edits, undo / redo of
every change, play / pause / step of the physics scene, dock tabs moved between docks
(`cargo run -p pragma-editor --release`; `-- --demo DIR` records and checks a scripted session, as
CI does for its `engine-e3-media` artifact). The `sandbox` (E1, E2) stays the tool for debugging
the runtime, the renderer and physics without the editor.

The first goal is a **minimal working editor** to debug the components visually. The way there is in the [roadmap](docs/roadmap.md): thin **editor slices** of each
component, taken from their own milestones ahead of order, assembled and checked here.

## The pragma ecosystem

```
pragma.engine (this repository)   pragma-editor, pragma-player, sandbox, examples
  ├─ pragma_engine_<component>     integration modules: platform, input, assets, renderer,
  │                                physics, audio, ui (DECISIONS #2)
  ├─ pragma.component-editor       editor library: model, commands, panels, tools
  ├─ pragma.component-runtime      App, modules, frame loop, transforms, scenes, supervisor
  ├─ components                    platform, input, assets, renderer, physics, audio, ui, math,
  │                                animation (Choreia), ai
  ├─ pragma.component-rhi          GPU abstraction: native Vulkan 1.2, a null device for tests
  ├─ pragma.component-ecs          World, queries, systems, schedules
  └─ pragma.core                   thread pool, frame graph, async tasks
plugins                            Soma (pragma.plugins-characters), Kinesis (pragma.plugins-vehicles),
                                   Kairos (pragma.plugins-profiler), …
```

## Design

- [Roadmap](docs/roadmap.md): the editor-first plan across the repositories
- [Decision log](DECISIONS.md)

## Building

```bash
cargo test --workspace --all-features
cargo run --release -p pragma-editor
cargo run --release -p sandbox -- --size 1920x1080   # --help lists the options of both
```

The programs need a Vulkan 1.2 driver: the GPU is reached through native Vulkan only, without
wgpu and without Direct3D (DECISIONS #39). Tests and headless runs use the null device.

The toolchain is pinned in `rust-toolchain.toml` (1.99.0); the minimum supported Rust version is
1.89: the siblings' 1.88 plus what Physis's dependencies need (DECISIONS #19). See [CONTRIBUTING.md](CONTRIBUTING.md) for the full check list.

## Reliability

The ecosystem's rules apply here too: pure Rust, no panics in library crates, typed errors,
layered crates, CI on Windows and Linux. The binaries are the only place where OS-specific
dependencies of the windowing stack enter the tree, through pragma.component-platform.

## Platforms

Windows and Linux (x86_64), with Vulkan 1.2. The reference machine is a GTX 650 with Windows 10.

## License

[MIT](LICENSE) © 2026 razed
