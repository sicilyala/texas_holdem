#!/usr/bin/env bash
set -euo pipefail

# From the repository root: bash script/orchestra/poker_table/start_game.sh
WORKSPACE_ROOT="$(git rev-parse --show-toplevel)"
CONFIG_PATH="${POKER_CONFIG_PATH:-$WORKSPACE_ROOT/config/game.json}"
OPEN_BROWSER=true
DEV_MODE=false

usage() {
	printf 'Usage: %s [--config_path PATH] [--dev] [--no_browser] [--help]\n' "$0"
	printf 'Start the local game and open the default browser. Press Ctrl+C to stop.\n'
	printf '  --dev  Hot-update the web UI and rebuild/restart Rust when source or config files change.\n'
}

while (($#)); do
	case "$1" in
	--config_path)
		if (($# < 2)) || [[ -z "$2" || "$2" == --* ]]; then
			printf 'Missing value for %s\n' "$1" >&2
			exit 2
		fi
		CONFIG_PATH="$2"
		shift 2
		;;
	--dev)
		DEV_MODE=true
		shift
		;;
	--no_browser)
		OPEN_BROWSER=false
		shift
		;;
	--help)
		usage
		exit 0
		;;
	*)
		printf 'Unknown option: %s\n' "$1" >&2
		usage >&2
		exit 2
		;;
	esac
done

cd "$WORKSPACE_ROOT"
for REQUIRED_COMMAND in cargo npm curl lsof; do
	if ! command -v "$REQUIRED_COMMAND" >/dev/null 2>&1; then
		printf 'Required command not found: %s\n' "$REQUIRED_COMMAND" >&2
		exit 1
	fi
done

for PORT in 3000 5173; do
	if lsof -nP -iTCP:"$PORT" -sTCP:LISTEN -t >/dev/null 2>&1; then
		printf 'Port %s is in use. Stop that service before starting the game.\n' "$PORT" >&2
		exit 1
	fi
done

# Give each service its own process group, including Cargo/npm child processes.
set -m
SERVER_PID=""
WEB_PID=""
cleanup() {
	trap - EXIT INT TERM
	printf '\nStopping the game services...\n'
	if [[ -n "$SERVER_PID" ]]; then
		kill -TERM -- "-$SERVER_PID" 2>/dev/null || true
	fi
	if [[ -n "$WEB_PID" ]]; then
		kill -TERM -- "-$WEB_PID" 2>/dev/null || true
	fi
	if [[ -n "$SERVER_PID" ]]; then
		wait "$SERVER_PID" 2>/dev/null || true
	fi
	if [[ -n "$WEB_PID" ]]; then
		wait "$WEB_PID" 2>/dev/null || true
	fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

export POKER_LISTEN_ADDR="127.0.0.1:3000"
export POKER_BACKEND_URL="http://127.0.0.1:3000"
GAME_URL="http://127.0.0.1:5173"

printf 'Starting the game. The first run may compile Rust and install web dependencies.\n'
SERVER_ARGS=(--config_path "$CONFIG_PATH")
if [[ "$DEV_MODE" == true ]]; then
	SERVER_ARGS+=(--dev)
	printf 'Dev mode: web edits use Vite HMR; Rust/config edits restart the server.\n'
	printf 'A server restart interrupts existing games. Create a new table after the restart.\n'
fi
bash "$WORKSPACE_ROOT/script/crates/poker_server/start_server.sh" "${SERVER_ARGS[@]}" &
SERVER_PID=$!
bash "$WORKSPACE_ROOT/script/web/poker_table/start_web.sh" &
WEB_PID=$!

check_services() {
	if ! kill -0 "$SERVER_PID" 2>/dev/null || ! kill -0 "$WEB_PID" 2>/dev/null; then
		printf 'A game service stopped. Check its output above.\n' >&2
		exit 1
	fi
}

STARTUP_DEADLINE=$((SECONDS + 600))
until curl --noproxy '*' --fail --silent --max-time 2 "$GAME_URL/" >/dev/null 2>&1 &&
	curl --noproxy '*' --fail --silent --max-time 2 "$GAME_URL/api/health" >/dev/null 2>&1; do
	check_services
	if ((SECONDS >= STARTUP_DEADLINE)); then
		printf 'The game did not become ready within 10 minutes. Check the output above.\n' >&2
		exit 1
	fi
	sleep 1
done
check_services

printf '\nGame ready: %s\nKeep this terminal open. Press Ctrl+C to stop.\n' "$GAME_URL"
if [[ "$OPEN_BROWSER" == true ]]; then
	if [[ "$(uname -s)" == Darwin ]]; then
		open "$GAME_URL" || printf 'Open %s in your browser.\n' "$GAME_URL" >&2
	elif command -v xdg-open >/dev/null 2>&1; then
		xdg-open "$GAME_URL" || printf 'Open %s in your browser.\n' "$GAME_URL" >&2
	else
		printf 'Open %s in your browser.\n' "$GAME_URL"
	fi
fi

while true; do
	check_services
	sleep 1
done
