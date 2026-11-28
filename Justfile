set shell := ["bash", "-euo", "pipefail", "-c"]

# Generate/update lockfiles in required order: Cargo -> uv -> npm
lock:
    cargo generate-lockfile
    cd rl && uv lock
    cd web && npm install --package-lock-only

# Install per-ecosystem dependencies
setup-rust:
    cargo fetch --locked

setup-web:
    npm --prefix web ci

setup-rl:
    cd rl && uv sync --locked

setup-train:
    cd rl && uv sync --locked --extra train

# Run services and smoke checks
server:
    bash script/crates/poker_server/start_server.sh

web:
    bash script/web/poker_table/start_web.sh

smoke-python:
    cd rl && uv run --locked --no-sync python -m poker_rl.smoke

# Rebuild PyO3 native extension after Rust changes
rebuild-python:
    cd rl && uv sync --locked --reinstall-package poker-engine --refresh-package poker-engine

rebuild-train:
    cd rl && uv sync --locked --extra train --reinstall-package poker-engine --refresh-package poker-engine

# Check, test, and build
check:
    cargo fmt --all -- --check
    cargo clippy --locked -p poker-core -p poker-agent -p poker-server --all-targets -- -D warnings
    npm --prefix web run check
    cd rl && uv run --locked --no-sync ruff check src tests

test:
    cargo test --locked -p poker-core -p poker-agent -p poker-server
    cd rl && uv run --locked --no-sync pytest

build:
    cargo build --release --locked -p poker-server
    npm --prefix web run build
