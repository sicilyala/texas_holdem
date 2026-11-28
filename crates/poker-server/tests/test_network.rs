use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Server {
    child: Child,
    address: String,
}

impl Server {
    fn spawn(path: &std::path::Path) -> Self {
        Self::spawn_with_config(
            path,
            std::path::Path::new(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../config/game.json"
            )),
        )
    }

    fn spawn_with_config(path: &std::path::Path, config_path: &std::path::Path) -> Self {
        let child = Command::new(env!("CARGO_BIN_EXE_poker-server"))
            .env("POKER_CONFIG_PATH", config_path)
            .current_dir(path.parent().unwrap())
            .env("POKER_DATABASE_PATH", path)
            .env("POKER_LISTEN_ADDR", "127.0.0.1:0")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut server = Self {
            child,
            address: String::new(),
        };
        let stdout = server.child.stdout.take().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let line = BufReader::new(stdout).lines().next();
            let _ = sender.send(line);
        });
        let line = receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("server did not report its address")
            .expect("server exited before reporting its address")
            .expect("failed reading the server address");
        server.address = line.split_once("http://").unwrap().1.to_owned();
        server
    }

    async fn http(
        &self,
        method: &str,
        route: &str,
        token: Option<&str>,
        body: Value,
    ) -> (u16, Value) {
        timeout(Duration::from_secs(5), async {
            let mut connection = TcpStream::connect(&self.address).await.unwrap();
            let body = if method == "GET" { String::new() } else { body.to_string() };
            let authorization = token.map_or_else(String::new, |value| format!("Authorization: Bearer {value}\r\n"));
            let request = format!(
                "{method} {route} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{authorization}\r\n{body}",
                self.address, body.len()
            );
            connection.write_all(request.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            connection.read_to_end(&mut bytes).await.unwrap();
            let raw = std::str::from_utf8(&bytes).unwrap();
            let (headers, body) = raw.split_once("\r\n\r\n").unwrap();
            let code = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
            let value = serde_json::from_str(body).unwrap_or_else(|_| json!(body));
            (code, value)
        }).await.expect("HTTP request timed out")
    }

    async fn connect(&self, game_id: &str, token: &str) -> (Socket, Value) {
        let (mut socket, _) = timeout(
            Duration::from_secs(5),
            connect_async(format!("ws://{}/ws/games/{game_id}", self.address)),
        )
        .await
        .unwrap()
        .unwrap();
        send(
            &mut socket,
            json!({"type":"authenticate", "seat_token":token}),
        )
        .await;
        let snapshot = receive(&mut socket, "snapshot").await;
        (socket, snapshot["view"].clone())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

async fn send(socket: &mut Socket, body: Value) {
    socket
        .send(Message::Text(body.to_string().into()))
        .await
        .unwrap();
}

async fn receive(socket: &mut Socket, kind: &str) -> Value {
    timeout(Duration::from_secs(5), async {
        loop {
            if let Message::Text(body) = socket.next().await.unwrap().unwrap() {
                let message: Value = serde_json::from_str(&body).unwrap();
                if message["type"] == kind {
                    return message;
                }
                assert_ne!(message["type"], "error", "{message}");
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {kind}"))
}

fn action(view: &Value, request_id: &str, kind: &str) -> Value {
    json!({
        "type":"action", "request_id":request_id,
        "hand_id":view["game"]["hand_id"], "attempt_id":view["game"]["attempt_id"],
        "street":view["game"]["street"], "state_version":view["state_version"],
        "action":{"type":kind}
    })
}

async fn create(server: &Server, request: &str, count: Option<u8>) -> Value {
    let mut body = json!({"request_id":request});
    if let Some(count) = count {
        body["player_count"] = json!(count);
    }
    let (status, response) = server.http("POST", "/api/games", None, body).await;
    assert_eq!(status, 201, "{response}");
    validate("SeatReceipt", &response);
    response
}

async fn start(server: &Server, route: &str, token: &str, request_id: &str) -> Value {
    let (status, response) = server
        .http(
            "POST",
            &format!("{route}/start"),
            Some(token),
            json!({"request_id":request_id}),
        )
        .await;
    assert_eq!(status, 200, "{response}");
    validate("StartReceipt", &response);
    response
}

fn validate(definition: &str, instance: &Value) {
    let mut schema: Value =
        serde_json::from_str(include_str!("../../../schemas/game.schema.json")).unwrap();
    schema.as_object_mut().unwrap().remove("anyOf");
    schema["$ref"] = json!(format!("#/$defs/{definition}"));
    if let Err(error) = jsonschema::validator_for(&schema)
        .unwrap()
        .validate(instance)
    {
        panic!("{definition}: {error}\n{instance}");
    }
}

#[tokio::test]
async fn test_host_deals_next_hand_after_atomic_settlement_and_refill() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("restart.sqlite3");
    let server = Server::spawn(&path);
    let host = create(&server, &"c".repeat(32), Some(2)).await;
    let id = host["game_id"].as_str().unwrap();
    let host_token = host["seat_token"].as_str().unwrap();
    let route = format!("/api/games/{id}");
    let (_, guest) = server
        .http(
            "POST",
            &format!("{route}/join"),
            None,
            json!({"request_id":"d".repeat(32)}),
        )
        .await;
    let guest_token = guest["seat_token"].as_str().unwrap();
    start(&server, &route, host_token, "start").await;
    let restart_route = format!("{route}/restart");
    let active_version = server
        .http("GET", &route, Some(host_token), Value::Null)
        .await
        .1["state_version"]
        .clone();
    let premature = json!({"request_id":"too-soon","state_version":active_version});
    assert_eq!(
        server
            .http("POST", &restart_route, Some(host_token), premature)
            .await
            .0,
        409
    );
    let (host_socket, host_view) = server.connect(id, host_token).await;
    let (guest_socket, guest_view) = server.connect(id, guest_token).await;
    let mut sockets = [host_socket, guest_socket];
    let mut views = [host_view, guest_view];
    for turn in 0..128 {
        if views[0]["status"] == "between_hands" {
            break;
        }
        let seat = views[0]["game"]["actor"].as_u64().unwrap() as usize;
        let legal = views[seat]["game"]["legal_actions"].as_array().unwrap();
        let kind = if legal.iter().any(|a| a["type"] == "ALL_IN") {
            "ALL_IN"
        } else if legal.iter().any(|a| a["type"] == "CALL") {
            "CALL"
        } else {
            "CHECK"
        };
        send(
            &mut sockets[seat],
            action(&views[seat], &format!("all-in-{turn}"), kind),
        )
        .await;
        receive(&mut sockets[seat], "ack").await;
        for (seat, socket) in sockets.iter_mut().enumerate() {
            views[seat] = receive(socket, "snapshot").await["view"].clone();
        }
    }
    let before = views[0].clone();
    validate("GameView", &before);
    assert_eq!(before["status"], "between_hands");
    assert_eq!(before["game"]["hand_id"], 1);
    assert_eq!(before["game"]["pot"], 0);
    assert!(before["deadline_unix_ms"].is_null());
    let settlement = &before["game"]["settlement"];
    assert_eq!(settlement["showdown"].as_array().unwrap().len(), 2);
    for (seat, result) in settlement["results"].as_array().unwrap().iter().enumerate() {
        assert_eq!(result["seat"], seat);
        let stack = &before["game"]["seats"][seat];
        assert_eq!(
            result["net_change"],
            stack["stack"].as_i64().unwrap() - stack["rebuy_total"].as_i64().unwrap() - 5000
        );
    }
    let mut stacks = before["game"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .map(|seat| {
            (
                seat["stack"].as_u64().unwrap(),
                seat["rebuy_total"].as_u64().unwrap(),
                seat["total_chips"].as_i64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    stacks.sort_unstable();
    // The board can tie. In either outcome the same hand must settle and stop.
    assert!(
        stacks == vec![(5000, 5000, 0), (10000, 0, 10000)] || stacks == vec![(5000, 0, 5000); 2]
    );
    let restart_body = json!({"request_id":"restart-once","state_version":before["state_version"]});
    // A refreshed client must still subscribe to the next hand on this table.
    sockets[1].close(None).await.unwrap();
    let (reconnected, refreshed) = server.connect(id, guest_token).await;
    sockets[1] = reconnected;
    assert_eq!(refreshed["game"]["settlement"], *settlement);
    let history_route = format!("{route}/hands/{}", before["game"]["hand_id"]);
    let history = server
        .http("GET", &history_route, Some(host_token), Value::Null)
        .await;
    assert_eq!(
        server
            .http(
                "POST",
                &restart_route,
                Some(guest_token),
                restart_body.clone()
            )
            .await
            .0,
        403
    );
    assert_eq!(
        server
            .http("POST", &restart_route, None, restart_body.clone())
            .await
            .0,
        401
    );
    let receipt = server
        .http(
            "POST",
            &restart_route,
            Some(host_token),
            restart_body.clone(),
        )
        .await;
    assert_eq!(receipt.0, 200, "{}", receipt.1);
    for (seat, socket) in sockets.iter_mut().enumerate() {
        views[seat] = receive(socket, "snapshot").await["view"].clone();
        validate("GameView", &views[seat]);
        assert_eq!(views[seat]["status"], "active");
        assert_eq!(views[seat]["players"], before["players"]);
    }
    let after = &views[0];
    assert_eq!(after["game"]["hand_id"], 2);
    assert!(after["game"]["settlement"].is_null());
    for seat in 0..2 {
        let old = &before["game"]["seats"][seat];
        let new = &after["game"]["seats"][seat];
        assert_eq!(
            new["stack"].as_u64().unwrap() + new["hand_paid"].as_u64().unwrap(),
            old["stack"].as_u64().unwrap()
        );
        assert_eq!(new["rebuy_total"], old["rebuy_total"]);
        assert_eq!(new["total_chips"], old["total_chips"]);
    }
    assert_eq!(
        server
            .http("POST", &restart_route, Some(host_token), restart_body)
            .await,
        receipt
    );
    assert_eq!(
        server
            .http("GET", &route, Some(host_token), Value::Null)
            .await
            .1,
        *after
    );
    assert_eq!(
        server
            .http("GET", &history_route, Some(host_token), Value::Null)
            .await,
        history
    );
    sockets[0].close(None).await.unwrap();
    sockets[1].close(None).await.unwrap();
    drop(server);
    let server = Server::spawn(&path);
    let archived = server
        .http("GET", &route, Some(host_token), Value::Null)
        .await
        .1;
    assert_eq!(archived["status"], "interrupted");
    assert_eq!(archived["game"]["seats"], after["game"]["seats"]);
}

#[tokio::test]
async fn test_o03_o04_o05_two_clients_settle_a_hand_and_replay_action() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("play.sqlite3");
    let server = Server::spawn(&path);
    assert_eq!(
        server.http("GET", "/api/health", None, Value::Null).await,
        (200, json!({"protocol_version":1}))
    );

    let host = create(&server, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", Some(2)).await;
    assert_eq!(
        create(&server, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", Some(2)).await,
        host
    );
    let game_id = host["game_id"].as_str().unwrap();
    let route = format!("/api/games/{game_id}");
    let guest_token = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let join_route = format!("{route}/join");
    let join = || server.http("POST", &join_route, None, json!({"request_id":guest_token}));
    let (status, guest) = join().await;
    assert_eq!(status, 201, "{guest}");
    assert_eq!(join().await, (201, guest.clone()));
    let host_token = host["seat_token"].as_str().unwrap();
    let guest_token = guest["seat_token"].as_str().unwrap();
    assert_eq!(server.http("GET", &route, None, Value::Null).await.0, 401);
    assert_eq!(
        server
            .http("GET", &route, Some(guest_token), Value::Null)
            .await
            .1["status"],
        "lobby"
    );
    assert_eq!(
        server
            .http(
                "POST",
                &format!("{route}/start"),
                Some(guest_token),
                json!({"request_id":"guest"})
            )
            .await
            .0,
        403
    );
    let started = start(&server, &route, host_token, "start").await;
    assert_eq!(start(&server, &route, host_token, "start").await, started);

    let (host_socket, host_view) = server.connect(game_id, host_token).await;
    let (guest_socket, guest_view) = server.connect(game_id, guest_token).await;
    let mut sockets = [host_socket, guest_socket];
    let mut views = [host_view, guest_view];
    let history_route = format!("{route}/hands/1");
    for (seat, view) in views.iter().enumerate() {
        validate("GameView", view);
        assert_eq!(
            view["game"]["seats"][seat]["hole_cards"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let hidden = &view["game"]["seats"][1 - seat]["hole_cards"];
        assert!(hidden.is_null() || hidden.as_array().is_some_and(Vec::is_empty));
        let token = [host_token, guest_token][seat];
        let (status, history) = server
            .http("GET", &history_route, Some(token), Value::Null)
            .await;
        assert_eq!(status, 200);
        validate("HandHistory", &history);
        let deals: Vec<_> = history["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|event| event["type"] == "hole_cards")
            .collect();
        assert_eq!(deals.len(), 1);
        assert_eq!(deals[0]["seat"], seat);
        assert_eq!(deals[0]["cards"], view["game"]["seats"][seat]["hole_cards"]);
    }

    {
        let actor = views[0]["game"]["actor"].as_u64().unwrap() as usize;
        {
            let mut under_raise = action(&views[actor], "below-minimum", "RAISE_TO");
            under_raise["action"]["amount"] = json!(24);
            send(&mut sockets[actor], under_raise).await;
            let error = receive(&mut sockets[actor], "error").await;
            validate("ServerMessage", &error);
            assert_eq!(error["code"], "illegal_action");
            assert_eq!(error["request_id"], "below-minimum");
            assert!(
                error["legal_actions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|spec| {
                        spec["type"] == "RAISE_TO" && spec["min_to"] == 40 && spec["max_to"] == 5000
                    })
            );
        }
        let request = action(&views[actor], "shove-0", "ALL_IN");
        validate("ClientMessage", &request);
        send(&mut sockets[actor], request.clone()).await;
        let receipt = receive(&mut sockets[actor], "ack").await;
        validate("ServerMessage", &receipt);
        {
            send(&mut sockets[actor], request.clone()).await;
        }
        for (index, socket) in sockets.iter_mut().enumerate() {
            views[index] = receive(socket, "snapshot").await["view"].clone();
        }
        {
            assert_eq!(receive(&mut sockets[actor], "ack").await, receipt);
            let mut conflict = request;
            conflict["action"]["type"] = json!("CALL");
            send(&mut sockets[actor], conflict.clone()).await;
            assert_eq!(
                receive(&mut sockets[actor], "error").await["code"],
                "request_id_conflict"
            );
            conflict["request_id"] = json!("outdated-action");
            send(&mut sockets[actor], conflict).await;
            assert_eq!(
                receive(&mut sockets[actor], "error").await["code"],
                "stale_state"
            );
            send(
                &mut sockets[actor],
                json!({"type":"undo","request_id":"shove-0"}),
            )
            .await;
            assert_eq!(
                receive(&mut sockets[actor], "error").await["code"],
                "invalid_request"
            );
            sockets[actor].close(None).await.unwrap();
        }

        let actor = 1 - actor;
        {
            let mut malformed = action(&views[actor], "invalid-amount", "CALL");
            malformed["action"]["amount"] = json!(-1);
            send(&mut sockets[actor], malformed).await;
            assert_eq!(
                receive(&mut sockets[actor], "error").await["code"],
                "invalid_request"
            );
        }
        send(&mut sockets[actor], action(&views[actor], "call-0", "CALL")).await;
        receive(&mut sockets[actor], "ack").await;
        let events = receive(&mut sockets[actor], "events").await;
        validate("ServerMessage", &events);
        let kinds: Vec<_> = events["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["type"].as_str().unwrap())
            .collect();
        let revealed = kinds
            .iter()
            .position(|kind| *kind == "cards_revealed")
            .unwrap();
        let board = kinds
            .iter()
            .position(|kind| *kind == "board_dealt")
            .unwrap();
        let settled = kinds
            .iter()
            .position(|kind| *kind == "hand_settled")
            .unwrap();
        assert!(revealed < board && board < settled);
        for (index, socket) in sockets.iter_mut().enumerate() {
            if index != actor {
                let token = [host_token, guest_token][index];
                (*socket, views[index]) = server.connect(game_id, token).await;
            } else {
                views[index] = receive(socket, "snapshot").await["view"].clone();
            }
        }
    }
    assert_eq!(views[0]["status"], "between_hands");
    assert_eq!(views[0]["game"]["hand_id"], 1);
    let (status, history) = server
        .http("GET", &history_route, Some(host_token), Value::Null)
        .await;
    assert_eq!(status, 200, "{history}");
    validate("HandHistory", &history);
    drop(sockets);
    drop(server);

    let restarted = Server::spawn(&path);
    assert_eq!(
        restarted
            .http("GET", &route, Some(host_token), Value::Null)
            .await
            .1["status"],
        "interrupted"
    );
    assert_eq!(
        restarted
            .http("GET", &history_route, Some(host_token), Value::Null)
            .await,
        (200, history)
    );
}

#[tokio::test]
async fn test_bots_fill_empty_seats_and_restart_archives_unfinished_hand() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("archive.sqlite3");
    let server = Server::spawn(&path);
    let host = create(&server, "cccccccccccccccccccccccccccccccc", None).await;
    let token = host["seat_token"].as_str().unwrap();
    let game_id = host["game_id"].as_str().unwrap();
    let route = format!("/api/games/{game_id}");
    let lobby = server.http("GET", &route, Some(token), Value::Null).await.1;
    assert_eq!(lobby["status"], "lobby");
    assert_eq!(lobby["player_count"], 5);
    assert_eq!(lobby["players"].as_array().unwrap().len(), 1);
    start(&server, &route, token, "start").await;
    let (mut socket, mut view) = server.connect(game_id, token).await;
    assert_eq!(
        view["players"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|player| player["kind"] == "bot")
            .count(),
        4
    );
    // A selective policy can let every bot fold before the host acts.
    // Deal the next hand in that case rather than waiting for a nonexistent turn.
    let mut redeals = 0;
    while view["game"]["actor"] != 0 {
        if view["status"] == "between_hands" {
            redeals += 1;
            assert!(redeals <= 8, "host did not receive a turn within one orbit");
            let (status, _) = server.http(
                "POST", &format!("{route}/restart"), Some(token),
                json!({"request_id":format!("await-host-{redeals}"), "state_version":view["state_version"]}),
            ).await;
            assert_eq!(status, 200);
        }
        let version = view["state_version"].as_u64().unwrap();
        loop {
            let next = receive(&mut socket, "snapshot").await["view"].clone();
            if next["state_version"].as_u64().unwrap() > version {
                view = next;
                break;
            }
        }
    }
    drop(socket);
    let (_, restored) = server.connect(game_id, token).await;
    assert_eq!(restored["state_version"], view["state_version"]);
    assert_eq!(restored["deadline_unix_ms"], view["deadline_unix_ms"]);
    let hand = view["game"]["hand_id"].as_u64().unwrap();
    let history_route = format!("{route}/hands/{hand}");
    let before = server
        .http("GET", &history_route, Some(token), Value::Null)
        .await;
    assert_eq!(before.0, 200);

    let host_two = create(&server, "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", None).await;
    let second_route = format!("/api/games/{}", host_two["game_id"].as_str().unwrap());
    let second_token = host_two["seat_token"].as_str().unwrap();
    let (status, joined) = server
        .http(
            "POST",
            &format!("{second_route}/join"),
            None,
            json!({"request_id":"ffffffffffffffffffffffffffffffff"}),
        )
        .await;
    assert_eq!(status, 201, "{joined}");
    let waiting = server
        .http("GET", &second_route, Some(second_token), Value::Null)
        .await
        .1;
    assert_eq!(waiting["status"], "lobby");
    assert!(waiting["game"].is_null());
    start(&server, &second_route, second_token, "start-two").await;
    let started = server
        .http("GET", &second_route, Some(second_token), Value::Null)
        .await
        .1;
    assert_eq!(
        started["players"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|player| player["kind"] == "bot")
            .count(),
        3
    );
    assert_eq!(
        server
            .http(
                "POST",
                &format!("{second_route}/join"),
                None,
                json!({"request_id":"00000000000000000000000000000000"})
            )
            .await
            .0,
        409
    );
    drop(server);

    let restarted = Server::spawn(&path);
    let (status, archived) = restarted
        .http("GET", &route, Some(token), Value::Null)
        .await;
    assert_eq!(status, 200, "{archived}");
    assert_eq!(archived["status"], "interrupted");
    assert!(archived["deadline_unix_ms"].is_null());
    assert!(archived["game"]["champion"].is_null());
    assert!(archived["game"]["actor"].is_null());
    assert_eq!(archived["game"]["legal_actions"], json!([]));
    validate("GameView", &archived);
    assert_eq!(
        restarted
            .http("GET", &history_route, Some(token), Value::Null)
            .await,
        before
    );
    let (status, _) = restarted
        .http(
            "POST",
            &format!("{route}/start"),
            Some(token),
            json!({"request_id":"start-after-restart"}),
        )
        .await;
    assert_eq!(status, 409);
    let _ = create(&restarted, "dddddddddddddddddddddddddddddddd", Some(2)).await;
}

#[tokio::test]
async fn test_runtime_config_snapshot_restart_and_player_bounds() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("settings.sqlite3");
    let config_path = directory.path().join("game.json");
    let mut settings: Value =
        serde_json::from_str(include_str!("../../../config/game.json")).unwrap();
    std::fs::write(&config_path, settings.to_string()).unwrap();
    let server = Server::spawn_with_config(&database, &config_path);
    let response = server.http("GET", "/api/config", None, Value::Null).await;
    assert_eq!(response, (200, settings.clone()));
    validate("GameConfig", &response.1);
    for count in [1, 9] {
        assert_eq!(
            server
                .http(
                    "POST",
                    "/api/games",
                    None,
                    json!({"request_id":format!("{count:032x}"),"player_count":count})
                )
                .await
                .0,
            400
        );
    }
    for count in [2, 8] {
        assert_eq!(
            server
                .http(
                    "POST",
                    "/api/games",
                    None,
                    json!({"request_id":format!("{count:032x}"),"player_count":count})
                )
                .await
                .0,
            201
        );
    }
    let original_host = create(&server, "abababababababababababababababab", None).await;
    settings["default_player_count"] = json!(3);
    settings["initial_chips"] = json!(2000);
    settings["small_blind"] = json!(5);
    settings["big_blind"] = json!(10);
    settings["action_timeout_seconds"] = json!(90);
    std::fs::write(&config_path, settings.to_string()).unwrap();
    assert_eq!(
        server.http("GET", "/api/config", None, Value::Null).await.1["big_blind"],
        20
    );
    drop(server);
    let server = Server::spawn_with_config(&database, &config_path);
    assert_eq!(
        server.http("GET", "/api/config", None, Value::Null).await.1,
        settings
    );
    assert_eq!(
        create(&server, "abababababababababababababababab", None).await,
        original_host
    );
    let host = create(&server, "dddddddddddddddddddddddddddddddd", None).await;
    let route = format!("/api/games/{}", host["game_id"].as_str().unwrap());
    let token = host["seat_token"].as_str().unwrap();
    assert_eq!(
        server.http("GET", &route, Some(token), Value::Null).await.1["player_count"],
        3
    );
    start(&server, &route, token, "start-settings").await;
    let view = server.http("GET", &route, Some(token), Value::Null).await.1;
    assert_eq!(view["game"]["current_bet"], 10);
    let total: u64 = view["game"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .map(|seat| seat["stack"].as_u64().unwrap() + seat["hand_paid"].as_u64().unwrap())
        .sum();
    assert_eq!(total, 6000);
    let remaining = view["deadline_unix_ms"].as_u64().unwrap()
        - std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
    assert!(remaining > 85_000 && remaining <= 90_000);
}
