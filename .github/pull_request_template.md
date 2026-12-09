## What and why

<!-- Briefly: what changes and which roadmap stage (E0–E4) / task it closes. -->

## Checklist

- [ ] `cargo fmt`, `clippy -D warnings`, `cargo test` pass locally
- [ ] `python tools/audit_workspace.py .` is clean
- [ ] New public items are documented, with a doctest example
- [ ] An integration module uses only its component's public API; a missing capability is requested in that component first
- [ ] Visual changes checked by hand in the sandbox or the editor on Windows or Linux (say which)
- [ ] No `unsafe` (`#![forbid(unsafe_code)]`)
- [ ] A new dependency or exception is recorded in `DECISIONS.md`
- [ ] `CHANGELOG.md` is updated (for notable changes)
