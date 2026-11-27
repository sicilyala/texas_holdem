# Texas Hold'em

Polyglot monorepo for a Texas Hold'em game engine, server, web UI, and reinforcement learning (RL) environment.

## Architecture

- `crates/poker-core`: Pure Rust game engine library (single source of truth for rules and state).
- `crates/poker-server`: Rust + Axum + Tokio authoritative HTTP/WebSocket server.
- `crates/poker-python`: PyO3 + maturin native Python bindings (`poker_engine`) over `poker-core`.
- `web/`: TypeScript + React + Vite frontend communicating with `poker-server`.
- `rl/`: Python RL project.
- `schemas/`: Cross-language JSON schemas.

## Tool chain Requirements

- Rust `1.97.1` (configured in `rust-toolchain.toml`), managed by `cargo`.
- Python `3.11.x` (configured in `rl/.python-version`), managed by `uv`.
- Node.js `22.x` (`>=22.12`, configured in `web/.nvmrc`), managed by `npm`.
- `just`: for the management of dependencies and tools across different languages; `Justfile`.
- Test tools: `pytest` for Python, `Vitest` for TypeScript, `Cargo Test` for Rust.
