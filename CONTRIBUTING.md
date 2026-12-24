# Contributing

## Before a PR

```bash
cargo fmt --all
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo doc --workspace --no-deps --all-features
python tools/audit_workspace.py .
cargo deny check
```

CI also runs the tests on the MSRV:

```bash
cargo +1.89 test --workspace --all-features --all-targets
```

CI also runs the `clear` example, the sandbox and the editor on real windows (X11 under Xvfb and
Wayland under headless weston) on lavapipe, under the Khronos validation layer with
synchronization validation. Any message of the layer fails the job, and so does a fault of a module:

```bash
python tools/validated.py --lavapipe --expect ", 0 faults" -- cargo run -p sandbox -- --frames 120 --no-vsync --lose-device 60
```

`--lose-device N` loses the GPU device in frame N, which the engine has to recover from
(DECISIONS #40). Without `--lavapipe` the same line runs on the machine's own driver. The hosted
Windows runners have no Vulkan driver: a change to windows, surfaces or the GPU path needs a run on
a Windows PC, with the list in `docs/roadmap.md`.

Golden images join this list in their stage (`docs/roadmap.md`).

## What lives here

- **The assembly** (`pragma_engine`): the app with its modules, used by the binaries.
- **Integration modules** (`pragma_engine_<component>`, DECISIONS #2): a runtime `Module` per
  component that places the component's work in phases, drives its frame and forwards its
  reports. A module depends on its own component and the runtime only, never on another module.
- **Binaries**: `sandbox`, `pragma-editor`, `pragma-player`.

Anything with its own algorithms belongs in a component, the runtime or the editor library. A
capability an integration module misses is added in the component first, by its process
(runtime DECISIONS #35), and linked from `docs/roadmap.md`.

## Rules

- No panics in library crates: typed errors (`EngineError` or a module's own
  `#[non_exhaustive]` enum via `thiserror`), no `unwrap`/`expect`/`panic!`/indexing. The binaries
  return errors from `main` and show them (DECISIONS #8).
- Time comes from the runtime's resources, never from a clock; everything machine-dependent
  enters a frame through `FrameInput`.
- Visual changes are checked by hand in the sandbox or the editor; say on which OS in the PR.
- No `unsafe` (`#![forbid(unsafe_code)]`).

## Dependencies

- Pure Rust only (`deny.toml`). Before adding one, run `cargo tree -e build -i cc` and the audit.
- The version goes only into `[workspace.dependencies]`; in the crate, `{ workspace = true }`.
- Unpublished pragma repositories are git dependencies pinned to a commit (DECISIONS #10).
- A new dependency or an exception to the rules means a row in `DECISIONS.md`.

## Commits

[Conventional Commits](https://www.conventionalcommits.org/): `feat(renderer): ...`,
`fix(sandbox): ...`, `docs: ...`, `ci: ...`. A breaking change is `feat(x)!: ...` plus an entry
in `CHANGELOG.md`.

Notable changes go under `## [Unreleased]` in `CHANGELOG.md` in the same PR.
