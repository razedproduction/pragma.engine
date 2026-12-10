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

## Status

**M0: repository foundation.** The workspace and CI are in place. The first goal is a
**minimal working editor** to debug the components visually. The way there is in the [roadmap](docs/roadmap.md): thin **editor slices** of each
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
  ├─ pragma.component-rhi          GPU abstraction over wgpu (Vulkan, D3D12)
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
```

The toolchain is pinned in `rust-toolchain.toml` (1.99.0); the minimum supported Rust version is
1.88, as in the siblings. See [CONTRIBUTING.md](CONTRIBUTING.md) for the full check list.

## Reliability

The ecosystem's rules apply here too: pure Rust, no panics in library crates, typed errors,
layered crates, CI on Windows and Linux. The binaries are the only place where OS-specific
dependencies of the windowing stack enter the tree, through pragma.component-platform.

## Platforms

Windows and Linux (x86_64).

## License

[MIT](LICENSE) © 2026 razed
