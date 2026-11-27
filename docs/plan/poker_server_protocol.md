# Poker server protocol

The local server implements protocol version `1` and game ruleset `NLHE-ST-FIXED-v1.2.0`. Run `just server` to listen on `127.0.0.1:3000` and use `output/poker.sqlite3`. Set `POKER_LISTEN_ADDR` to change the socket address. Use one server process per database file. [Protocol schema](../../schemas/game.schema.json) · [Game rules](../rule/TEXAS_HOLDEM_RULES.zh-CN.md)

## Create and start a match

| Method and path | Request | Response |
|---|---|---|
| `GET /api/health` | No body | `200` with `{"protocol_version":1}` |
| `GET /api/config` | None | Loaded game configuration |
| `POST /api/games` | `request_id` and optional `player_count` from 2 to 8, default 5 | `201` with `game_id`, `seat_id`, `seat_token` |
| `POST /api/games/{id}/join` | `request_id` | `201` with the joining player's seat and token |
| `POST /api/games/{id}/start` | Host token and `request_id` | `200` with `game_id` and `state_version` |
| `POST /api/games/{id}/restart` | Host token, `request_id`, and the settled snapshot’s `state_version` | `200` with `game_id` and `state_version` |
| `GET /api/games/{id}` | Seat token | `200` with the seat's current match view |
| `GET /api/games/{id}/hands/{hand_id}` | Seat token | `200` with the seat's ordered events for the hand, including any earlier attempts |

For create and join, generate a random request ID of 32 to 128 hexadecimal characters, keep it private, and reuse it if the response is lost. It can retrieve the original seat token. Start and action request IDs contain 1 to 128 characters. For authenticated HTTP operations send `Authorization: Bearer SEAT_TOKEN`. Seats are zero-based and assigned in clockwise order. The host owns seat 0. On start, the server assigns bots to all open seats, locks the player list, and deals the first hand. A full lobby still waits for the host to start.

## Play over WebSocket

After each hand settles, the table enters `between_hands` with no action deadline. The server refills each zero-stack seat with `initial_stack` and adds that positive amount to `rebuy_total`. Each seat starts with `total_chips` equal to `initial_stack`; at settlement it is recalculated as the available stack minus cumulative refills. `stack` remains live during betting while the ledger retains the previous settlement. Keep the WebSocket connected for the host’s next deal. Restart requests are idempotent and advance the hand ID only from the specified settled snapshot.

Connect to `/ws/games/{id}` and use the first text frame to authenticate. The server binds the connection to the seat and returns a `snapshot` with `view`, including `state_version`, the active position, the authenticated player's legal actions, and `deadline_unix_ms`. Reconnect with the same token to get the current view. A network disconnect leaves the current 60-second deadline in effect.

```json
{"type":"authenticate","seat_token":"SEAT_TOKEN"}
```

Use the current snapshot's version and hand fields for every new action. The request ID identifies one action by this seat in this match. If the response is lost, retry the same frame with the original ID and fields. The server returns the original `ack` and version. Reusing an ID with different fields returns `request_id_conflict`. `BET_TO` and `RAISE_TO` take integer chips for the total contribution on the current street. Use the actor's `legal_actions` to choose the action and amount.

```json
{"type":"action","request_id":"turn-1","hand_id":1,"attempt_id":1,"street":"preflop","state_version":3,"action":{"type":"RAISE_TO","amount":60}}
```

Confirmed transitions are persisted before the server sends `ack`, broadcasts `events`, or sends the new `snapshot`. A transition can include settlement for one hand and cards for the next. Use `hand_id` and `attempt_id` on each event. If you reconnect, use the current snapshot and fetch the prior hand over HTTP for missed events. Errors carry `code` and `message`, plus `request_id` when the server can associate the error with a WebSocket action. `illegal_action` gives the acting seat its current `legal_actions`, including the minimum and maximum amounts for legal bets or raises.

The settled snapshot includes `game.settlement` until the next deal. The snapshot and `hand_settled` event use the same payouts and per-seat `net_change`, measured before any refill. At a showdown, `showdown` lists the remaining seats in descending hand strength, with tied places and the five cards used for each result. An uncontested pot has an empty ranking and only the payout is reported.

## Service faults and restart

During a live service process, a table pauses on a storage or game-state fault. It preserves the remaining action time and resumes from the last confirmed state when possible. A voided hand keeps its original positions and starting stacks, records the void, and restarts with a fresh deck and a new attempt number.

After any service restart, earlier match records are read-only. A finished match keeps its result. An unfinished match is reported as `interrupted`, with its last confirmed history and no further actions or payouts. A completed result remains available to the original seats. This is a server limitation on cross-process recovery under ruleset `NLHE-ST-FIXED-v1.2.0`.

## Shared game configuration

`config/game.json` at the repository root is the single settings source. Defaults are 2–8 players (5 by default), blinds 10/20, 5,000 chips per player (250 BB), a chip unit of 1, and 60 seconds per action. The ruleset remains `NLHE-ST-FIXED-v1.2.0`.

The server reads and validates the file once before opening its listener or database. Run `bash script/crates/poker_server/start_server.sh --config_path config/game.json`; CLI overrides `POKER_CONFIG_PATH`, which overrides the root default. Relative paths resolve from the repository root through this script. A direct binary launch uses `POKER_CONFIG_PATH`, or `config/game.json` relative to its working directory. Missing or invalid configuration stops startup. Restart after editing; active processes retain their loaded settings. Refresh the browser after restart. The browser uses `GET /api/config` without rebuilding.

The protocol schema checks structure and integer representation; the loaded configuration supplies current player and chip limits. Historical records remain read-only after restart and keep their original values.

RL callers load once per session with `from poker_rl.config import load_config; settings = load_config()`. An explicit `Path` supports a configuration outside the source checkout. The PyO3 binding validates the same JSON with the core parser.
