# Texas Hold'em

Polyglot monorepo for a Texas Hold'em game engine, server, web UI, and reinforcement learning (RL) environment.

## Architecture

- `crates/poker-core`: Pure Rust game engine library (single source of truth for rules and state).
- `crates/poker-server`: Rust + Axum + Tokio authoritative HTTP/WebSocket server.
- `crates/poker-python`: PyO3 + maturin native Python bindings (`poker_engine`) over `poker-core`.
- `web/`: TypeScript + React + Vite frontend communicating with `poker-server`.
- `rl/`: Python 3.11 + `uv` RL project (`poker_rl`), with optional PyTorch `train` dependencies.
- `schemas/`: Cross-language JSON schemas.

## Toolchain Requirements

- Rust `1.97.1` (configured in `rust-toolchain.toml`)
- Python `3.11.x` (configured in `rl/.python-version`)
- Node.js `22.x` (`>=22.12`, configured in `web/.nvmrc`)
- `uv`, `npm`, `just`

## Common Commands

```bash
# 1. Generate lockfiles (first-time setup with network access)
just lock

# 2. Install only the modules you need
just setup-rust
just setup-web
just setup-rl
# just setup-train   # optional: installs PyTorch training dependencies

# 3. Verify and run
just check
just test
just smoke-python
just server
just web
```
