#!/usr/bin/env bash
set -euo pipefail

# From the repository root: bash script/web/poker_table/start_web.sh
if (($#)); then
	printf 'Usage: %s\n' "$0" >&2
	exit 2
fi

workspace_root="$(git rev-parse --show-toplevel)"
cd "$workspace_root"
if [[ ! -x web/node_modules/.bin/vite ]]; then
	npm --prefix web ci
fi
exec npm --prefix web run dev -- --strictPort
