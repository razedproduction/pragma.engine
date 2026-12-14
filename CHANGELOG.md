# Changelog

The format is [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versioning is [SemVer](https://semver.org/).

## [Unreleased]

### Added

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

### Changed

- `pragma_ecs` 1.1.0 (manual event update for the runtime, ecs E1).
