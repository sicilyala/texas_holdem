#!/usr/bin/env bash
set -euo pipefail

# From the repository root: bash script/crates/poker_server/start_server.sh
workspace_root="$(git rev-parse --show-toplevel)"

config_path="${POKER_CONFIG_PATH:-$workspace_root/config/game.json}"
dev_mode=false

while (($#)); do
	case "$1" in
	--config_path)
		if (($# < 2)) || [[ -z "$2" || "$2" == --* ]]; then
			printf 'Missing value for --config_path\n' >&2
			exit 2
		fi
		config_path="$2"
		shift 2
		;;
	--dev)
		dev_mode=true
		shift
		;;
	--help)
		printf 'Usage: %s [--config_path PATH] [--dev]\n' "$0"
		printf '  --dev  Rebuild and restart on Rust source, manifest, or game config changes.\n'
		exit 0
		;;
	*)
		printf 'Unknown option: %s\n' "$1" >&2
		exit 2
		;;
	esac
done

cd "$workspace_root"
export POKER_CONFIG_PATH="$config_path"
export POKER_DATABASE_PATH="output/poker.sqlite3"
if [[ "$dev_mode" == false ]]; then
	exec cargo run --locked -p poker-server
fi

# Poll source files with standard shell tools; no extra watcher is required.
watch_marker="$(mktemp /tmp/poker-server-watch.XXXXXX)"
check_marker="$(mktemp /tmp/poker-server-check.XXXXXX)"
service_pid=""
stop_service() {
	if [[ -n "$service_pid" ]]; then
		kill -TERM "$service_pid" 2>/dev/null || true
		wait "$service_pid" 2>/dev/null || true
		service_pid=""
	fi
}
cleanup() {
	trap - EXIT INT TERM
	stop_service
	rm -f "$watch_marker" "$check_marker"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

source_files() {
	find crates/poker-core crates/poker-agent crates/poker-server -type f \
		\( -name '*.rs' -o -name 'Cargo.toml' \) "$@"
	find Cargo.toml Cargo.lock "$config_path" -type f "$@" 2>/dev/null || true
}

target_dir="${CARGO_TARGET_DIR:-$workspace_root/target}"
previous_files=""
first_build=true
printf 'Watching Rust sources, Cargo manifests, Cargo.lock, and %s (1 second interval).\n' "$config_path"
while true; do
	# Keep the checkpoint from before the scan so edits during a build are caught.
	touch "$check_marker"
	current_files="$(source_files -print | LC_ALL=C sort)"
	changed_files="$(source_files -newer "$watch_marker" -print)"
	if [[ "$first_build" == true || "$current_files" != "$previous_files" || -n "$changed_files" ]]; then
		first_build=false
		previous_files="$current_files"
		touch -r "$check_marker" "$watch_marker"
		stop_service
		printf '\nBuilding the development server...\n'
		cargo build --locked -p poker-server --target-dir "$target_dir" &
		service_pid=$!
		if wait "$service_pid"; then
			service_pid=""
			"$target_dir/debug/poker-server" &
			service_pid=$!
		else
			service_pid=""
			printf 'Build failed. Fix the code and save to retry.\n' >&2
		fi
	elif [[ -n "$service_pid" ]] && ! kill -0 "$service_pid" 2>/dev/null; then
		wait "$service_pid" 2>/dev/null || true
		service_pid=""
		printf 'Server stopped. Save a source or config file to retry.\n' >&2
	fi
	sleep 1
done
