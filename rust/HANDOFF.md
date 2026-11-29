# Handoff — Phase 5 Complete (`rust/desktop` Verified)

## Current State
- **Backend port (`rust/app`)**: Waves 0, 1, and 2 are `done` (`lifted: true`, `0.0%` fallback, `392/392` replay, `9/9` unit tests, release `server.exe` smoke-tested).
- **Desktop shell (`rust/desktop`)**: Phase 5 is `done` (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` `6/6`, release `mineradio-desktop.exe` built cleanly, 6 valid RGBA icons in `rust/desktop/icons/`, `rustls-tls` with zero OpenSSL in `Cargo.lock`, strict `#[cfg(windows)]` isolation).
- **In progress**: Phase 6 (`.github/workflows/ci.yml`, `.github/workflows/release.yml`, `.gitignore`, `README.md`, `CHANGELOG.md`, and staged explicit-path commit prep) is `claimed` by `ci-release`.
- **Next up**: Verify Phase 6 pre-push checks, commit explicit Mineradio paths, push `main`, and tag/release `v4.0.0`.
- **Broken / Blockers**: None.

## Key Pointers
- Migration tracker: [MAP.md](MAP.md)
- Generated port measurement: [PORT_MAP.md](PORT_MAP.md)
- Active ADRs: [DECISIONS.md](DECISIONS.md) (`ADR-001` through `ADR-006`)
- Domain mapping & port rules: [GLOSSARY.md](GLOSSARY.md), [RULES.md](RULES.md)
- Tauri v2 desktop crate & config: [desktop/Cargo.toml](desktop/Cargo.toml), [desktop/tauri.conf.json](desktop/tauri.conf.json), [research/tauri-desktop.md](research/tauri-desktop.md)
- Lifted backend crate & replay cases: [app/Cargo.toml](app/Cargo.toml), [app/src/lib.rs](app/src/lib.rs), [app-cases/](app-cases/)
- Skill to load next: `C:\Users\ADMIN\.agents\skills\rust-anything\whole-app.md`
