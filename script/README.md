# Workflows

- `crates/poker_server/start_server.sh` runs the local poker server with SQLite match history; `--dev` rebuilds and restarts it after Rust or configuration changes.
- `web/poker_table/start_web.sh` serves the playable browser table and connects it to the running poker server.
- `orchestra/poker_table/start_game.sh` starts both game services and opens the browser; `--dev` enables web hot updates and automatic Rust rebuilds and server restarts.
