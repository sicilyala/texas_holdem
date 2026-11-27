use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use poker_core::{Game, RULESET_ID, Transition};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::protocol::Failure;
use crate::store::HistoryWrite;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Lobby,
    Active,
    BetweenHands,
    Paused,
    Finished,
}

impl Status {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Lobby => "lobby",
            Self::Active => "active",
            Self::BetweenHands => "between_hands",
            Self::Paused => "paused",
            Self::Finished => "finished",
        }
    }

    pub(crate) fn storage_name(self) -> &'static str {
        // A table remains open between hands. The archive marks it interrupted on service restart.
        if self == Self::BetweenHands {
            "active"
        } else {
            self.name()
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Deadline {
    pub at: Instant,
    unix_ms: u64,
}

impl Deadline {
    pub(crate) fn after(remaining: Duration) -> Self {
        let wall_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self {
            at: Instant::now() + remaining,
            unix_ms: (wall_time + remaining).as_millis() as u64,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Fault {
    Storage,
    InvalidGame { recoverable: bool },
}

#[derive(Clone)]
pub(crate) struct Table {
    config: poker_core::GameConfig,
    pub id: String,
    pub capacity: u8,
    // Seats are assigned in clockwise order. A bot has no client credential.
    pub tokens: Vec<Option<String>>,
    pub version: u64,
    pub status: Status,
    pub game: Option<Game>,
    pub deadline: Option<Deadline>,
    pub fault: Option<(Fault, Duration)>,
    current_hand: Option<u64>,
    current_history: Vec<Vec<Value>>,
}

pub(crate) struct Update {
    pub version: u64,
    pub events: Vec<Vec<Value>>,
    pub views: Vec<Value>,
}

impl Table {
    pub(crate) fn lobby(
        id: String,
        capacity: u8,
        owner: String,
        config: poker_core::GameConfig,
    ) -> Self {
        Self {
            config,
            id,
            capacity,
            tokens: vec![Some(owner)],
            version: 1,
            status: Status::Lobby,
            game: None,
            deadline: None,
            fault: None,
            current_hand: None,
            current_history: vec![Vec::new(); usize::from(capacity)],
        }
    }

    pub(crate) fn seat(&self, token: &str) -> Result<usize, Failure> {
        self.tokens
            .iter()
            .position(|member| member.as_deref() == Some(token))
            .ok_or_else(Failure::unauthorized)
    }

    pub(crate) fn view(&self, seat: usize) -> Value {
        let players: Vec<_> = self
            .tokens
            .iter()
            .enumerate()
            .map(|(id, token)| {
                json!({
                    "seat_id": id,
                    "kind": if token.is_some() { "human" } else { "bot" },
                    "is_host": id == 0,
                })
            })
            .collect();
        let mut game = self.game.as_ref().map(|game| json!(game.observation(seat)));
        if self.status == Status::Paused
            && let Some(view) = &mut game
        {
            view["actor"] = Value::Null;
            view["legal_actions"] = json!([]);
        }
        json!({
            "game_id":self.id, "protocol_version":poker_core::protocol_version(), "ruleset_version": RULESET_ID,
            "status": self.status.name(), "player_count":self.capacity, "seat_id":seat, "players":players,
            "state_version":self.version, "deadline_unix_ms":self.deadline.map(|d| d.unix_ms), "game":game,
        })
    }

    pub(crate) fn views(&self) -> Vec<Value> {
        (0..self.tokens.len()).map(|seat| self.view(seat)).collect()
    }

    pub(crate) fn saved(&self, views: &[Value]) -> Value {
        json!({"seat_tokens":self.tokens, "views":views})
    }

    pub(crate) fn new_turn(&mut self) {
        if self.game.as_ref().and_then(Game::actor).is_some() {
            self.status = Status::Active;
            self.deadline = Some(Deadline::after(Duration::from_secs(
                self.config.action_timeout_seconds,
            )));
        } else {
            self.status = if self.game.as_ref().is_some_and(Game::awaiting_next_hand) {
                Status::BetweenHands
            } else {
                Status::Finished
            };
            self.deadline = None;
        }
        self.fault = None;
    }

    // Retain one hand in memory. A transition can settle the old hand and deal the next.
    pub(crate) fn record(
        &mut self,
        transition: &Transition,
    ) -> (Vec<HistoryWrite>, Vec<Vec<Value>>) {
        let hand_now = self
            .game
            .as_ref()
            .expect("a transition belongs to an active game")
            .observation(0)
            .hand_id;
        let mut rows = Vec::new();
        let mut frames = Vec::with_capacity(self.tokens.len());
        for (seat, history) in self
            .current_history
            .iter_mut()
            .enumerate()
            .take(self.tokens.len())
        {
            let mut by_hand = BTreeMap::new();
            if let Some(previous) = self.current_hand {
                by_hand.insert(previous, std::mem::take(history));
            }
            let mut frame = Vec::new();
            for event in transition.for_seat(seat) {
                let hand = event.hand_id;
                let value = json!(event);
                by_hand.entry(hand).or_default().push(value.clone());
                frame.push(value);
            }
            for (hand, events) in by_hand {
                let view = json!({"game_id":self.id, "hand_id":hand, "ruleset_version":RULESET_ID, "events":events});
                rows.push(HistoryWrite {
                    hand_id: hand,
                    seat,
                    view,
                });
                if hand == hand_now {
                    *history = events;
                }
            }
            frames.push(frame);
        }
        self.current_hand = Some(hand_now);
        (rows, frames)
    }
}
