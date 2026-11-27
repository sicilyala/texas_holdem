# Poker server protocol

The local server implements protocol version `1` and game ruleset `NLHE-ST-FIXED-v1.0.0`. Run `just server` to listen on `127.0.0.1:3000` and use `output/poker.sqlite3`. Set `POKER_LISTEN_ADDR` to change the socket address. Use one server process per database file. [Protocol schema](../../schemas/game.schema.json) · [Game rules](../rule/TEXAS_HOLDEM_RULES.zh-CN.md)

## Create and start a match

| Method and path | Request | Response |
|---|---|---|
| `GET /api/health` | No body | `200` with `{"protocol_version":1}` |
| `POST /api/games` | `request_id` and optional `player_count` from 2 to 9, default 6 | `201` with `game_id`, `seat_id`, `seat_token` |
| `POST /api/games/{id}/join` | `request_id` | `201` with the joining player's seat and token |
| `POST /api/games/{id}/start` | Host token and `request_id` | `200` with `game_id` and `state_version` |
| `GET /api/games/{id}` | Seat token | `200` with the seat's current match view |
| `GET /api/games/{id}/hands/{hand_id}` | Seat token | `200` with the seat's ordered events for the hand, including any earlier attempts |

For create and join, generate a random request ID of 32 to 128 hexadecimal characters, keep it private, and reuse it if the response is lost. It can retrieve the original seat token. Start and action request IDs contain 1 to 128 characters. For authenticated HTTP operations send `Authorization: Bearer SEAT_TOKEN`. Seats are zero-based and assigned in clockwise order. The host owns seat 0. On start, the server assigns bots to all open seats, locks the player list, and deals the first hand. A full lobby still waits for the host to start.

## Play over WebSocket

Connect to `/ws/games/{id}` and use the first text frame to authenticate. The server binds the connection to the seat and returns a `snapshot` with `view`, including `state_version`, the active position, the authenticated player's legal actions, and `deadline_unix_ms`. Reconnect with the same token to get the current view. A network disconnect leaves the current 30-second deadline in effect.

```json
{"type":"authenticate","seat_token":"SEAT_TOKEN"}
```

Use the current snapshot's version and hand fields for every new action. The request ID identifies one action by this seat in this match. If the response is lost, retry the same frame with the original ID and fields. The server returns the original `ack` and version. Reusing an ID with different fields returns `request_id_conflict`. `BET_TO` and `RAISE_TO` take integer chips for the total contribution on the current street. Use the actor's `legal_actions` to choose the action and amount.

```json
{"type":"action","request_id":"turn-1","hand_id":1,"attempt_id":1,"street":"preflop","state_version":3,"action":{"type":"RAISE_TO","amount":300}}
```

Confirmed transitions are persisted before the server sends `ack`, broadcasts `events`, or sends the new `snapshot`. A transition can include settlement for one hand and cards for the next. Use `hand_id` and `attempt_id` on each event. If you reconnect, use the current snapshot and fetch the prior hand over HTTP for missed events. Errors carry `code` and `message`, plus `request_id` when the server can associate the error with a WebSocket action. `illegal_action` gives the acting seat its current `legal_actions`, including the minimum and maximum amounts for legal bets or raises.

## Service faults and restart

During a live service process, a table pauses on a storage or game-state fault. It preserves the remaining action time and resumes from the last confirmed state when possible. A voided hand keeps its original positions and starting stacks, records the void, and restarts with a fresh deck and a new attempt number.

After any service restart, earlier match records are read-only. A finished match keeps its result. An unfinished match is reported as `interrupted`, with its last confirmed history and no further actions or payouts. A completed result remains available to the original seats. This is a server limitation on cross-process recovery under ruleset `NLHE-ST-FIXED-v1.0.0`.
