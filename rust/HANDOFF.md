# Handoff — Release `v4.0.0` Cross-Compile & Fallback CI

## Current State
- **Backend port (`rust/app`)**: Waves 0, 1, and 2 are `done` (`lifted: true`, `0.0%` fallback, `392/392` replay, `9/9` unit tests, release `server.exe` smoke-tested).
- **Desktop shell (`rust/desktop`)**: Phase 5 is `done` (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` `6/6`, release `mineradio-desktop.exe` built cleanly, 6 valid RGBA icons in `rust/desktop/icons/`, `rustls-tls` with zero OpenSSL in `Cargo.lock`, strict `#[cfg(windows)]` isolation).
- **`main` push & GitHub Actions**: Commit `f032ca8` (1,401 explicit Mineradio files, version `4.0.0`, `.github/workflows/ci.yml` and `.github/workflows/release.yml`) is pushed to `origin/main`. GitHub Actions execution on `khanhle1306uet` is disabled at the account level (`HTTP 422`), so no Actions runs triggered.
- **In progress**: `ci-release` is building `dist-v4/` locally via `cargo-zigbuild` (Linux `x86_64` & `aarch64` server binaries + Windows `server.exe` + `Mineradio-Global-4.0.0-windows-x86_64-portable.zip` + `SHA256SUMS.txt`) and adding `azure-pipelines.yml` (3-OS CI/release fallback).
- **Next up**: `@verifier` verifies `dist-v4/`, `azure-pipelines.yml`, `.gitignore`, `MAP.md`, and `HANDOFF.md`, then commit/push remaining CI/doc updates and publish Release `v4.0.0`.
- **Broken / Blockers**: GitHub Actions account-level disable (`HTTP 422`); mitigated via `azure-pipelines.yml` + local `cargo-zigbuild` cross-compilation.

## Key Pointers
- Migration tracker: [MAP.md](MAP.md)
- Generated port measurement: [PORT_MAP.md](PORT_MAP.md)
- Active ADRs: [DECISIONS.md](DECISIONS.md) (`ADR-001` through `ADR-006`)
- Domain mapping & port rules: [GLOSSARY.md](GLOSSARY.md), [RULES.md](RULES.md)
- Tauri v2 desktop crate & config: [desktop/Cargo.toml](desktop/Cargo.toml), [desktop/tauri.conf.json](desktop/tauri.conf.json), [research/tauri-desktop.md](research/tauri-desktop.md)
- Lifted backend crate & replay cases: [app/Cargo.toml](app/Cargo.toml), [app/src/lib.rs](app/src/lib.rs), [app-cases/](app-cases/)
- Skill to load next: `C:\Users\ADMIN\.agents\skills\rust-anything\whole-app.md`
