use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::http::StatusCode;
use poker_core::{Action, ActionSpec, Game, GameError, Transition};
use rand::Rng;
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::time::Instant;

use crate::protocol::{Create, Failure, NextHand, Play, RequestId, valid_request_id};
use crate::store::{ReceiptWrite, Store, StoredGame};
use crate::table::{Deadline, Fault, Status, Table, Update};

const BOT_DELAY: Duration = Duration::from_millis(100);
const FAULT_RETRY_DELAY: Duration = Duration::from_secs(1);
type Result<T> = std::result::Result<T, Failure>;

fn locked<T>(mutex: &Mutex<T>) -> Result<MutexGuard<'_, T>> {
    mutex.lock().map_err(|_| Failure::internal())
}

fn token() -> String {
    format!("{:032x}", rand::random::<u128>())
}

fn admission_id(id: &str) -> Result<()> {
    if !(32..=128).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure::new(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Use a secret request_id with 32 to 128 hexadecimal digits.",
        ));
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct Service(Arc<Inner>);

struct Inner {
    store: Store,
    config: poker_core::GameConfig,
    rooms: Mutex<HashMap<String, Arc<Room>>>,
}

struct Room {
    table: Mutex<Table>,
    updates: broadcast::Sender<Arc<Update>>,
}

pub(crate) struct Subscription {
    pub seat: usize,
    pub view: Value,
    pub updates: broadcast::Receiver<Arc<Update>>,
}

impl Service {
    pub(crate) fn new(store: Store, config: poker_core::GameConfig) -> Self {
        Self(Arc::new(Inner {
            store,
            config,
            rooms: Mutex::new(HashMap::new()),
        }))
    }

    fn saved_game(&self, id: &str) -> Result<StoredGame> {
        self.0
            .store
            .load_game(id)
            .map_err(|_| Failure::unavailable())?
            .ok_or_else(Failure::missing_game)
    }

    fn room(&self, id: &str) -> Result<Arc<Room>> {
        if let Some(room) = locked(&self.0.rooms)?.get(id).cloned() {
            return Ok(room);
        }
        self.saved_game(id)?;
        Err(Failure::conflict(
            "game_archived",
            "This game is available as history.",
        ))
    }

    fn replay(&self, scope: &str, id: &str, request: &Value) -> Result<Option<Value>> {
        let saved = self
            .0
            .store
            .load_receipt(scope, id)
            .map_err(|_| Failure::unavailable())?;
        match saved {
            None => Ok(None),
            Some(saved) if saved.request == *request => Ok(Some(saved.response)),
            Some(_) => Err(Failure::conflict(
                "request_id_conflict",
                "This request_id already identifies another request.",
            )),
        }
    }

    pub(crate) fn create(&self, request: Create) -> Result<Value> {
        admission_id(&request.request_id)?;
        let mut rooms = locked(&self.0.rooms)?;
        let body = json!(request);
        if let Some(response) = self.replay("create", &request.request_id, &body)? {
            return Ok(response);
        }
        let count = request
            .player_count
            .unwrap_or(self.0.config.default_player_count);
        if !self.0.config.player_counts().contains(&count) {
            return Err(Failure::bad_request());
        }
        let owner = token();
        let table = Table::lobby(token(), count, owner.clone(), self.0.config.clone());
        let response = json!({"game_id": table.id, "seat_id":0, "seat_token":owner});
        let receipt = ReceiptWrite {
            scope: "create".into(),
            request_id: request.request_id,
            request: body,
            response: response.clone(),
        };
        self.0
            .store
            .save(
                &table.id,
                table.status.name(),
                &table.saved(&table.views()),
                &[],
                Some(&receipt),
            )
            .map_err(|_| Failure::unavailable())?;
        let (updates, _) = broadcast::channel(64);
        rooms.insert(
            table.id.clone(),
            Arc::new(Room {
                table: Mutex::new(table),
                updates,
            }),
        );
        Ok(response)
    }

    pub(crate) fn join(&self, id: &str, request: RequestId) -> Result<Value> {
        admission_id(&request.request_id)?;
        let scope = format!("join/{id}");
        let body = json!(request);
        // A lost seat response can still be recovered after this process restarts.
        if let Some(response) = self.replay(&scope, &request.request_id, &body)? {
            return Ok(response);
        }
        let room = self.room(id)?;
        let mut current = locked(&room.table)?;
        if let Some(response) = self.replay(&scope, &request.request_id, &body)? {
            return Ok(response);
        }
        Self::lobby(&current)?;
        if current.tokens.len() == usize::from(current.capacity) {
            return Err(Failure::conflict("lobby_full", "All seats are occupied."));
        }
        let mut next = current.clone();
        let seat_token = token();
        let response = json!({"game_id":id, "seat_id":next.tokens.len(), "seat_token": seat_token});
        next.tokens.push(Some(seat_token));
        let receipt = ReceiptWrite {
            scope,
            request_id: request.request_id,
            request: body,
            response: response.clone(),
        };
        self.commit(&room, &mut current, next, None, Some(&receipt))?;
        Ok(response)
    }

    fn lobby(table: &Table) -> Result<()> {
        if table.status != Status::Lobby {
            return Err(Failure::conflict("game_started", "Seating is closed."));
        }
        Ok(())
    }

    pub(crate) fn start(&self, id: &str, token: &str, request: RequestId) -> Result<Value> {
        self.deal(id, token, request.request_id, None)
    }

    pub(crate) fn restart(&self, id: &str, token: &str, request: NextHand) -> Result<Value> {
        self.deal(id, token, request.request_id, Some(request.state_version))
    }

    fn deal(
        &self,
        id: &str,
        token: &str,
        request_id: String,
        settled_version: Option<u64>,
    ) -> Result<Value> {
        if !valid_request_id(&request_id) {
            return Err(Failure::bad_request());
        }
        let room = self.room(id)?;
        let mut current = locked(&room.table)?;
        if current.seat(token)? != 0 {
            return Err(Failure::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Only the host can start this game.",
            ));
        }
        let (operation, body) = match settled_version {
            Some(version) => (
                "restart",
                json!({"request_id": request_id, "state_version": version}),
            ),
            None => ("start", json!({"request_id": request_id})),
        };
        let scope = format!("{operation}/{id}");
        if let Some(response) = self.replay(&scope, &request_id, &body)? {
            return Ok(response);
        }
        if let Some(version) = settled_version {
            if current.status != Status::BetweenHands || current.version != version {
                return Err(Failure::conflict(
                    "stale_state",
                    "The hand is still in progress or the table state changed.",
                ));
            }
        } else {
            Self::lobby(&current)?;
        }
        let mut next = current.clone();
        let opening = if settled_version.is_some() {
            next.game
                .as_mut()
                .ok_or_else(Failure::internal)?
                .next_hand()
                .map_err(|_| Failure::internal())?
        } else {
            next.tokens.resize(usize::from(next.capacity), None);
            let game = Game::hosted(&self.0.config, next.capacity, rand::random())
                .map_err(|_| Failure::internal())?;
            let opening = game.opening_transition().clone();
            next.game = Some(game);
            opening
        };
        next.new_turn();
        let response = json!({"game_id":id, "state_version":next.version + 1});
        let receipt = ReceiptWrite {
            scope,
            request_id,
            request: body,
            response: response.clone(),
        };
        self.commit(&room, &mut current, next, Some(&opening), Some(&receipt))?;
        Ok(response)
    }

    fn archive_seat(archive: &StoredGame, token: &str) -> Result<usize> {
        archive.snapshot["seat_tokens"]
            .as_array()
            .and_then(|tokens| {
                tokens
                    .iter()
                    .position(|entry| entry.as_str() == Some(token))
            })
            .ok_or_else(Failure::unauthorized)
    }

    pub(crate) fn view(&self, id: &str, token: &str) -> Result<Value> {
        let room = locked(&self.0.rooms)?.get(id).cloned();
        if let Some(room) = room {
            let table = locked(&room.table)?;
            return Ok(table.view(table.seat(token)?));
        }
        let archive = self.saved_game(id)?;
        let seat = Self::archive_seat(&archive, token)?;
        let mut view = archive.snapshot["views"]
            .get(seat)
            .cloned()
            .ok_or_else(Failure::internal)?;
        view["status"] = json!(archive.status);
        if archive.status == "interrupted" {
            view["deadline_unix_ms"] = Value::Null;
            if view["game"].is_object() {
                view["game"]["actor"] = Value::Null;
                view["game"]["legal_actions"] = json!([]);
            }
        }
        Ok(view)
    }

    pub(crate) fn history(&self, id: &str, token: &str, hand: u64) -> Result<Value> {
        let archive = self.saved_game(id)?;
        let seat = Self::archive_seat(&archive, token)?;
        self.0
            .store
            .load_hand(id, hand, seat)
            .map_err(|_| Failure::unavailable())?
            .ok_or_else(|| Failure::new(StatusCode::NOT_FOUND, "hand_not_found", "Hand not found."))
    }

    pub(crate) fn subscribe(&self, id: &str, token: &str) -> Result<Subscription> {
        let room = self.room(id)?;
        let table = locked(&room.table)?;
        let seat = table.seat(token)?;
        Ok(Subscription {
            seat,
            view: table.view(seat),
            updates: room.updates.subscribe(),
        })
    }

    pub(crate) fn play(
        &self,
        id: &str,
        seat: usize,
        action: Play,
        received: Instant,
    ) -> Result<Value> {
        if !valid_request_id(&action.request_id) {
            return Err(Failure::bad_request());
        }
        let room = self.room(id)?;
        let mut current = locked(&room.table)?;
        let scope = format!("actions/{id}/{seat}");
        let body = json!(action);
        match self.replay(&scope, &action.request_id, &body) {
            Ok(Some(response)) => return Ok(response),
            Ok(None) => {}
            Err(error) => {
                if error.code == "store_unavailable" {
                    self.pause(&room, &mut current, Fault::Storage);
                }
                return Err(error);
            }
        }
        if current.status == Status::Paused {
            return Err(Failure::conflict("game_paused", "The game is paused."));
        }
        if current.status != Status::Active || current.version != action.state_version {
            return Err(Failure::conflict(
                "stale_state",
                "The turn or game state changed.",
            ));
        }
        let game = current.game.as_ref().ok_or_else(Failure::internal)?;
        let view = game.observation(seat);
        if (view.hand_id, view.attempt_id, view.street)
            != (action.hand_id, action.attempt_id, action.street)
        {
            return Err(Failure::conflict(
                "stale_state",
                "The hand, attempt, or betting round changed.",
            ));
        }
        if current
            .deadline
            .is_some_and(|deadline| received > deadline.at)
        {
            return Err(Failure::conflict(
                "deadline_expired",
                "The turn deadline passed.",
            ));
        }
        let response = json!({"type":"ack","request_id":action.request_id,"state_version":current.version + 1});
        let receipt = ReceiptWrite {
            scope,
            request_id: action.request_id,
            request: body,
            response: response.clone(),
        };
        self.act(
            &room,
            &mut current,
            |game| game.step(seat, action.action),
            Some(&receipt),
        )?;
        Ok(response)
    }

    fn act(
        &self,
        room: &Arc<Room>,
        current: &mut Table,
        perform: impl FnOnce(&mut Game) -> std::result::Result<Transition, GameError>,
        receipt: Option<&ReceiptWrite>,
    ) -> Result<()> {
        let mut next = current.clone();
        let game = next.game.as_mut().ok_or_else(Failure::internal)?;
        let transition = perform(game).map_err(|error| match error {
            GameError::NotYourTurn => {
                Failure::conflict("not_your_turn", "Another player must act.")
            }
            GameError::IllegalAction => {
                let mut failure = Failure::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "illegal_action",
                    "This action is not legal.",
                );
                failure.legal_actions = current
                    .game
                    .as_ref()
                    .and_then(|game| game.actor().map(|seat| game.legal_actions(seat)));
                failure
            }
            _ => {
                // The failed candidate may be inconsistent while the committed state
                // still contains the exact deck, cursor and betting position.
                let recoverable = current
                    .game
                    .as_ref()
                    .is_some_and(|game| game.validate().is_ok());
                self.pause(room, current, Fault::InvalidGame { recoverable });
                Failure::conflict("game_paused", "The game is paused for a rules fault.")
            }
        })?;
        next.new_turn();
        self.commit(room, current, next, Some(&transition), receipt)
    }

    // A turn, its per-seat hand records and its receipt become visible as one operation.
    fn commit(
        &self,
        room: &Arc<Room>,
        current: &mut Table,
        mut next: Table,
        transition: Option<&Transition>,
        receipt: Option<&ReceiptWrite>,
    ) -> Result<()> {
        next.version += 1;
        let (histories, events) = transition.map(|t| next.record(t)).unwrap_or_default();
        let views = next.views();
        if self
            .0
            .store
            .save(
                &next.id,
                next.status.storage_name(),
                &next.saved(&views),
                &histories,
                receipt,
            )
            .is_err()
        {
            self.pause(room, current, Fault::Storage);
            return Err(Failure::unavailable());
        }
        *current = next;
        let _ = room.updates.send(Arc::new(Update {
            version: current.version,
            events,
            views,
        }));
        self.schedule(room, current);
        Ok(())
    }

    fn pause(&self, room: &Arc<Room>, table: &mut Table, fault: Fault) {
        if table.status != Status::Active {
            return;
        }
        let remaining = table
            .deadline
            .take()
            .map(|d| d.at.saturating_duration_since(Instant::now()))
            .unwrap_or_default();
        table.status = Status::Paused;
        table.fault = Some((fault, remaining));
        let _ = room.updates.send(Arc::new(Update {
            version: table.version,
            events: vec![],
            views: table.views(),
        }));
        self.schedule(room, table);
    }

    fn schedule(&self, room: &Arc<Room>, table: &Table) {
        let wake = match table.status {
            Status::Paused => Instant::now() + FAULT_RETRY_DELAY,
            Status::Active => {
                let Some(deadline) = table.deadline else {
                    return;
                };
                let Some(actor) = table.game.as_ref().and_then(Game::actor) else {
                    return;
                };
                if table.tokens[actor].is_none() {
                    deadline.at.min(Instant::now() + BOT_DELAY)
                } else {
                    deadline.at
                }
            }
            _ => return,
        };
        let room = Arc::downgrade(room);
        let inner = Arc::downgrade(&self.0);
        let version = table.version;
        let status = table.status;
        tokio::spawn(async move {
            tokio::time::sleep_until(wake).await;
            if let (Some(room), Some(inner)) = (room.upgrade(), inner.upgrade()) {
                let _ =
                    tokio::task::spawn_blocking(move || Service(inner).wake(room, version, status))
                        .await;
            }
        });
    }

    fn wake(&self, room: Arc<Room>, version: u64, status: Status) -> Result<()> {
        let mut table = locked(&room.table)?;
        if (table.version, table.status) != (version, status) {
            return Ok(());
        }
        if status == Status::Paused {
            if let Err(error) = self.recover(&room, &mut table) {
                self.schedule(&room, &table);
                return Err(error);
            }
            return Ok(());
        }
        let game = table.game.as_ref().ok_or_else(Failure::internal)?;
        let seat = game.actor().ok_or_else(Failure::internal)?;
        if table.tokens[seat].is_none() && table.deadline.is_some_and(|d| Instant::now() < d.at) {
            let action =
                bot_action(&game.observation(seat).legal_actions).ok_or_else(Failure::internal)?;
            self.act(&room, &mut table, |game| game.step(seat, action), None)
        } else {
            self.act(&room, &mut table, Game::timeout, None)
        }
    }

    fn recover(&self, room: &Arc<Room>, current: &mut Table) -> Result<()> {
        let (fault, remaining) = current.fault.ok_or_else(Failure::internal)?;
        let mut next = current.clone();
        let transition = match fault {
            Fault::Storage | Fault::InvalidGame { recoverable: true } => {
                // Failed candidates were never installed. This is the last confirmed deck and turn.
                next.status = Status::Active;
                next.fault = None;
                next.deadline = Some(Deadline::after(remaining));
                None
            }
            Fault::InvalidGame { recoverable: false } => {
                let game = next.game.as_mut().ok_or_else(Failure::internal)?;
                let redeal = game
                    .void_hand("invalid game state")
                    .map_err(|_| Failure::internal())?;
                next.new_turn();
                Some(redeal)
            }
        };
        self.commit(room, current, next, transition.as_ref(), None)
    }
}

fn bot_action(legal: &[ActionSpec]) -> Option<Action> {
    if legal.is_empty() {
        return None;
    }
    let mut rng = rand::rng();
    Some(match legal[rng.random_range(0..legal.len())] {
        ActionSpec::Fold => Action::Fold,
        ActionSpec::Check => Action::Check,
        ActionSpec::Call { .. } => Action::Call,
        ActionSpec::BetTo { min_to, max_to } => Action::BetTo {
            amount: rng.random_range(min_to..=max_to),
        },
        ActionSpec::RaiseTo { min_to, max_to } => Action::RaiseTo {
            amount: rng.random_range(min_to..=max_to),
        },
        ActionSpec::AllIn { .. } => Action::AllIn,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn config() -> poker_core::GameConfig {
        poker_core::GameConfig::from_json(include_str!("../../../config/game.json")).unwrap()
    }
    fn turn_time() -> Duration {
        Duration::from_secs(config().action_timeout_seconds)
    }
    use rusqlite::Connection;

    /// No bot or network timing can turn these two seats into an uncontrolled game.
    fn heads_up(store: Store) -> (Service, String, Arc<Room>) {
        let service = Service::new(store, config());
        let host = service
            .create(Create {
                request_id: "a".repeat(32),
                player_count: Some(2),
            })
            .unwrap();
        let id = host["game_id"].as_str().unwrap().to_owned();
        service
            .join(
                &id,
                RequestId {
                    request_id: "b".repeat(32),
                },
            )
            .unwrap();
        service
            .start(
                &id,
                host["seat_token"].as_str().unwrap(),
                RequestId {
                    request_id: "start".into(),
                },
            )
            .unwrap();
        let room = service.room(&id).unwrap();
        (service, id, room)
    }

    fn command(room: &Room, action: Action, request_id: &str) -> (usize, Play) {
        let table = room.table.lock().unwrap();
        let game = table.game.as_ref().unwrap();
        let seat = game.actor().unwrap();
        let view = game.observation(seat);
        (
            seat,
            Play {
                request_id: request_id.into(),
                hand_id: view.hand_id,
                attempt_id: view.attempt_id,
                street: view.street,
                state_version: table.version,
                action,
            },
        )
    }

    #[tokio::test(start_paused = true)]
    async fn test_o01_o02_scheduler_checks_or_folds_without_a_client() {
        for free_check in [true, false] {
            let (service, id, room) = heads_up(Store::memory().unwrap());
            if free_check {
                let (seat, play) = command(&room, Action::Call, "complete-the-blind");
                service.play(&id, seat, play, Instant::now()).unwrap();
            }
            let mut updates = room.updates.subscribe();
            tokio::time::advance(turn_time()).await;
            let update = updates.recv().await.unwrap();
            let action = update.events[0]
                .iter()
                .find(|event| event["type"] == "action_taken")
                .unwrap();
            assert_eq!(action["timed_out"], true);
            assert_eq!(
                action["action"]["type"],
                if free_check { "CHECK" } else { "FOLD" }
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn test_o06_o09_failed_commit_freezes_and_resumes_the_same_deck_with_twelve_seconds() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("fault.sqlite3");
        let (service, id, room) = heads_up(Store::open(&path).unwrap());
        let operator = Connection::open(&path).unwrap();
        let mut expected = room.table.lock().unwrap().game.as_ref().unwrap().clone();
        let (seat, play) = command(&room, Action::Call, "lost-write");
        let seat_token = room.table.lock().unwrap().tokens[seat].clone().unwrap();
        let history = service.history(&id, &seat_token, play.hand_id).unwrap();
        let version = play.state_version;

        tokio::time::advance(Duration::from_secs(48)).await;
        operator
            .execute_batch(
                "CREATE TRIGGER fail_save BEFORE INSERT ON games
            BEGIN SELECT RAISE(FAIL, 'simulate a failed archive write'); END",
            )
            .unwrap();
        assert_eq!(
            service
                .play(&id, seat, play, Instant::now())
                .unwrap_err()
                .code,
            "store_unavailable"
        );
        {
            let table = room.table.lock().unwrap();
            assert_eq!(table.status, Status::Paused);
            assert_eq!(table.fault.unwrap().1, Duration::from_secs(12));
            assert_eq!(table.version, version);
        }
        assert_eq!(service.history(&id, &seat_token, 1).unwrap(), history);
        assert!(
            service
                .0
                .store
                .load_receipt(&format!("actions/{id}/{seat}"), "lost-write")
                .unwrap()
                .is_none()
        );
        // A retry while the database remains unavailable is still a pause.
        assert!(service.wake(room.clone(), version, Status::Paused).is_err());
        tokio::time::advance(Duration::from_secs(30)).await;
        let mut updates = room.updates.subscribe();
        operator.execute_batch("DROP TRIGGER fail_save").unwrap();
        let restored = updates.recv().await.unwrap();
        assert_eq!(restored.views[seat]["status"], "active");
        let mut actual = {
            let table = room.table.lock().unwrap();
            let remaining = table
                .deadline
                .unwrap()
                .at
                .saturating_duration_since(Instant::now());
            assert_eq!(remaining, Duration::from_secs(12));
            table.game.as_ref().unwrap().clone()
        };
        assert_eq!(expected.observation(seat), actual.observation(seat));
        assert_eq!(service.history(&id, &seat_token, 1).unwrap(), history);
        // The original private deck determines the entire runout, even beyond the visible flop.
        for action in [Action::AllIn, Action::Call] {
            let actor = expected.actor().unwrap();
            assert_eq!(
                expected.step(actor, action).unwrap().events,
                actual.step(actor, action).unwrap().events
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn test_o07_rules_fault_voids_one_attempt_and_redeals_in_the_same_positions() {
        let (service, id, room) = heads_up(Store::memory().unwrap());
        let (actor, request) = command(&room, Action::Call, "before-fault");
        service.play(&id, actor, request, Instant::now()).unwrap();
        let before = room
            .table
            .lock()
            .unwrap()
            .game
            .as_ref()
            .unwrap()
            .observation(actor);
        // The core verifies corrupted decks; inject that classification into the running scheduler.
        service.pause(
            &room,
            &mut room.table.lock().unwrap(),
            Fault::InvalidGame { recoverable: false },
        );
        let mut updates = room.updates.subscribe();
        tokio::time::advance(FAULT_RETRY_DELAY).await;
        let recovery = updates.recv().await.unwrap();
        let after = &recovery.views[actor]["game"];
        assert_eq!(after["hand_id"], before.hand_id);
        assert_eq!(after["attempt_id"], before.attempt_id + 1);
        assert_eq!(after["button"], before.button);
        assert_eq!(after["small_blind"], before.small_blind);
        assert_eq!(after["big_blind"], before.big_blind);
        let events = &recovery.events[actor];
        let reason = events
            .iter()
            .position(|e| e["type"] == "hand_voided")
            .unwrap();
        let redeal = events
            .iter()
            .position(|e| e["type"] == "hand_started")
            .unwrap();
        assert!(reason < redeal);
        assert_eq!(events[reason]["restored_stacks"], json!([5_000, 5_000]));
        let token = room.table.lock().unwrap().tokens[actor].clone().unwrap();
        let persisted = service.history(&id, &token, before.hand_id).unwrap();
        assert!(
            persisted["events"]
                .as_array()
                .unwrap()
                .contains(&events[reason])
        );
    }

    #[tokio::test(start_paused = true)]
    async fn test_rejected_inconsistent_candidate_recovers_the_confirmed_game() {
        let (service, _id, room) = heads_up(Store::memory().unwrap());
        let saved = room
            .table
            .lock()
            .unwrap()
            .game
            .as_ref()
            .unwrap()
            .observation(0);
        {
            let mut table = room.table.lock().unwrap();
            let error = service
                .act(&room, &mut table, |_| Err(GameError::InvalidState), None)
                .unwrap_err();
            assert_eq!(error.code, "game_paused");
        }
        let mut updates = room.updates.subscribe();
        tokio::time::advance(FAULT_RETRY_DELAY).await;
        let recovery = updates.recv().await.unwrap();
        assert_eq!(recovery.views[0]["status"], "active");
        assert_eq!(recovery.views[0]["game"], json!(saved));
        assert!(recovery.events.is_empty());
    }

    #[test]
    fn test_bot_uses_only_the_current_amount_range() {
        for _ in 0..100 {
            let legal = [ActionSpec::BetTo {
                min_to: 100,
                max_to: 110,
            }];
            assert!(matches!(
                bot_action(&legal),
                Some(Action::BetTo { amount: 100..=110 })
            ));
            let legal = [ActionSpec::RaiseTo {
                min_to: 320,
                max_to: 320,
            }];
            assert_eq!(bot_action(&legal), Some(Action::RaiseTo { amount: 320 }));
        }
        assert!(bot_action(&[]).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn test_bots_finish_the_hand_then_wait_for_the_host() {
        let service = Service::new(Store::memory().unwrap(), config());
        let admission = service
            .create(Create {
                request_id: "a".repeat(32),
                player_count: Some(3),
            })
            .unwrap();
        let id = admission["game_id"].as_str().unwrap();
        let host_token = admission["seat_token"].as_str().unwrap();
        let room = service.room(id).unwrap();
        let game = (0..32)
            .map(|seed| Game::hosted(&config(), 3, [seed; 32]).unwrap())
            .find(|game| game.actor() == Some(0))
            .unwrap();
        {
            let mut current = locked(&room.table).unwrap();
            let mut next = current.clone();
            next.tokens.resize(3, None);
            let opening = game.opening_transition().clone();
            next.game = Some(game);
            next.new_turn();
            service
                .commit(&room, &mut current, next, Some(&opening), None)
                .unwrap();
        }
        let (seat, fold) = command(&room, Action::Fold, "host-folds");
        service.play(id, seat, fold, Instant::now()).unwrap();

        let mut stream = room.updates.subscribe();
        let settled = tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                let update = stream.recv().await.unwrap();
                if update.views[0]["status"] == "between_hands" {
                    break update.views[0].clone();
                }
            }
        })
        .await
        .unwrap();
        tokio::time::advance(turn_time()).await;
        assert_eq!(service.view(id, host_token).unwrap(), settled);

        service
            .restart(
                id,
                host_token,
                NextHand {
                    request_id: "next-hand-with-bots".into(),
                    state_version: settled["state_version"].as_u64().unwrap(),
                },
            )
            .unwrap();
        let next = service.view(id, host_token).unwrap();
        assert_eq!(next["players"], settled["players"]);
        assert_eq!(next["game"]["hand_id"], 2);
    }

    #[tokio::test(start_paused = true)]
    async fn test_an_action_and_timeout_for_one_version_cannot_both_commit() {
        let (service, id, room) = heads_up(Store::memory().unwrap());
        let (actor, call) = command(&room, Action::Call, "call-before-deadline");
        let old_version = call.state_version;
        tokio::time::advance(turn_time() - Duration::from_millis(1)).await;
        let accepted = service.play(&id, actor, call, Instant::now()).unwrap();
        tokio::time::advance(Duration::from_millis(1)).await;
        service
            .wake(room.clone(), old_version, Status::Active)
            .unwrap();
        assert_eq!(
            accepted["state_version"],
            room.table.lock().unwrap().version
        );

        let (actor, check) = command(&room, Action::Check, "check-after-timeout");
        let expected_version = check.state_version;
        let mut updates = room.updates.subscribe();
        tokio::time::advance(turn_time()).await;
        assert_eq!(updates.recv().await.unwrap().version, expected_version + 1);
        assert_eq!(
            service
                .play(&id, actor, check, Instant::now())
                .unwrap_err()
                .code,
            "stale_state"
        );
        let token = room.table.lock().unwrap().tokens[actor].clone().unwrap();
        let history = service.history(&id, &token, 1).unwrap();
        let actions: Vec<_> = history["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["type"] == "action_taken")
            .collect();
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0]["timed_out"], false);
        assert_eq!(actions[1]["timed_out"], true);
    }
}
