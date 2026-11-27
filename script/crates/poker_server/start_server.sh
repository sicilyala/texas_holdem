#!/usr/bin/env bash
set -euo pipefail

# From the repository root: bash script/crates/poker_server/start_server.sh --database_path output/poker.sqlite3
workspace_root="$(git rev-parse --show-toplevel)"
database_path="${POKER_DATABASE_PATH:-output/poker.sqlite3}"

while (($#)); do
	case "$1" in
	--database_path)
		if (($# < 2)) || [[ -z "$2" || "$2" == --* ]]; then
			printf 'Missing value for --database_path\n' >&2
			exit 2
		fi
		database_path="$2"
		shift 2
		;;
	--help)
		printf 'Usage: %s [--database_path PATH]\n' "$0"
		exit 0
		;;
	*)
		printf 'Unknown option: %s\n' "$1" >&2
		exit 2
		;;
	esac
done

cd "$workspace_root"
export POKER_DATABASE_PATH="$database_path"
exec cargo run --locked -p poker-server
