use std::{cmp::Reverse, error::Error, fmt};

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha12Rng;
use serde::{Deserialize, Serialize};

use crate::GameConfig;

use crate::{
    cards::{Card, shuffled_deck},
    hand_eval::{BestHand, evaluate_best},
    settlement::{Pot, settle, uncalled_refund},
};

#[cfg(test)]
#[path = "test_game.rs"]
mod tests;

pub const RULESET_ID: &str = "NLHE-ST-FIXED-v1.2.0";

pub type Seat = usize;
pub type Chips = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Street {
    Preflop,
    Flop,
    Turn,
    River,
    Showdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
pub enum Action {
    #[serde(deserialize_with = "no_action_fields")]
    Fold,
    #[serde(deserialize_with = "no_action_fields")]
    Check,
    #[serde(deserialize_with = "no_action_fields")]
    Call,
    BetTo {
        amount: Chips,
    },
    RaiseTo {
        amount: Chips,
    },
    #[serde(deserialize_with = "no_action_fields")]
    AllIn,
}

// Serde's tagged unit variants normally ignore payload fields. Only BET_TO
// and RAISE_TO may carry an amount on this protocol.
fn no_action_fields<'de, D: serde::Deserializer<'de>>(input: D) -> Result<(), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct NoFields {}

    NoFields::deserialize(input).map(|_| ())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ActionSpec {
    Fold,
    Check,
    Call { amount: Chips },
    BetTo { min_to: Chips, max_to: Chips },
    RaiseTo { min_to: Chips, max_to: Chips },
    AllIn { amount: Chips },
}

impl ActionSpec {
    fn accepts(self, action: Action) -> bool {
        match (self, action) {
            (Self::Fold, Action::Fold)
            | (Self::Check, Action::Check)
            | (Self::Call { .. }, Action::Call)
            | (Self::AllIn { .. }, Action::AllIn) => true,
            (Self::BetTo { min_to, max_to }, Action::BetTo { amount })
            | (Self::RaiseTo { min_to, max_to }, Action::RaiseTo { amount }) => {
                (min_to..=max_to).contains(&amount)
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameError {
    InvalidPlayerCount,
    NotYourTurn,
    IllegalAction,
    Finished,
    InvalidState,
}

impl fmt::Display for GameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPlayerCount => "player count is outside the configured range",
            Self::NotYourTurn => "it is not this seat's turn",
            Self::IllegalAction => "action or target is outside the legal actions for this turn",
            Self::Finished => "the match has finished",
            Self::InvalidState => "the hand state is inconsistent",
        })
    }
}

impl Error for GameError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerView {
    pub ruleset_id: String,
    pub hand_id: u64,
    pub attempt_id: u32,
    pub street: Street,
    pub actor: Option<Seat>,
    pub champion: Option<Seat>,
    pub button: Seat,
    /// The physical marker may refer to an empty seat after an elimination.
    pub small_blind: Seat,
    pub big_blind: Seat,
    pub current_bet: Chips,
    pub last_full_raise: Chips,
    pub pot: Chips,
    pub board: Vec<Card>,
    pub seats: Vec<SeatView>,
    pub legal_actions: Vec<ActionSpec>,
    #[serde(default)]
    pub settlement: Option<HandSettlement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatView {
    pub seat: Seat,
    pub start_stack: Chips,
    pub stack: Chips,
    pub rebuy_total: Chips,
    /// The chip balance recorded at the most recent settlement.
    pub total_chips: i64,
    pub street_paid: Chips,
    pub hand_paid: Chips,
    pub folded: bool,
    pub all_in: bool,
    pub rank: Option<usize>,
    pub hole_cards: Option<[Card; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartingSeat {
    pub seat: Seat,
    pub start_stack: Chips,
    pub blind_paid: Chips,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatResult {
    pub seat: Seat,
    pub start_stack: Chips,
    pub end_stack: Chips,
    pub hand_paid: Chips,
    pub net_change: i64,
    pub rank: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShowdownResult {
    pub seat: Seat,
    pub place: usize,
    pub best_hand: BestHand,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandSettlement {
    pub pots: Vec<Pot>,
    pub results: Vec<SeatResult>,
    pub champion: Option<Seat>,
    #[serde(default)]
    pub showdown: Vec<ShowdownResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevealedCards {
    pub seat: Seat,
    pub cards: [Card; 2],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicEvent {
    pub hand_id: u64,
    pub attempt_id: u32,
    pub street: Street,
    #[serde(flatten)]
    pub kind: PublicEventKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PublicEventKind {
    HandStarted {
        ruleset_id: String,
        button: Seat,
        small_blind: Seat,
        big_blind: Seat,
        seats: Vec<StartingSeat>,
    },
    ActionTaken {
        seat: Seat,
        action: Action,
        timed_out: bool,
        paid: Chips,
        street_paid: Chips,
        hand_paid: Chips,
        stack: Chips,
        current_bet: Chips,
        last_full_raise: Chips,
    },
    Refund {
        seat: Seat,
        amount: Chips,
    },
    BoardDealt {
        cards: Vec<Card>,
    },
    CardsRevealed {
        players: Vec<RevealedCards>,
    },
    HandSettled(HandSettlement),
    HandVoided {
        reason: String,
        restored_stacks: Vec<Chips>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerEvent {
    pub hand_id: u64,
    pub attempt_id: u32,
    pub street: Street,
    #[serde(flatten)]
    pub kind: PlayerEventKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PlayerEventKind {
    Public(PublicEventKind),
    Private(PrivateEventKind),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PrivateEventKind {
    HoleCards { seat: Seat, cards: [Card; 2] },
}

#[derive(Clone)]
struct PrivateDeal {
    after_public_event: usize,
    cards: Vec<Option<[Card; 2]>>,
}

/// One command can settle a hand and deal the next. Only the per-seat projection
/// inserts that player's private deal into the ordered public event stream.
#[derive(Clone, Default)]
pub struct Transition {
    pub events: Vec<PublicEvent>,
    private_deals: Vec<PrivateDeal>,
}

impl Transition {
    pub fn for_seat(&self, seat: Seat) -> Vec<PlayerEvent> {
        let mut result = Vec::with_capacity(self.events.len() + self.private_deals.len());
        let mut deals = self.private_deals.iter().peekable();
        for (index, event) in self.events.iter().enumerate() {
            let record = |kind| PlayerEvent {
                hand_id: event.hand_id,
                attempt_id: event.attempt_id,
                street: event.street,
                kind,
            };
            result.push(record(PlayerEventKind::Public(event.kind.clone())));
            if let Some(deal) = deals.next_if(|deal| deal.after_public_event == index)
                && let Some(Some(cards)) = deal.cards.get(seat)
            {
                result.push(record(PlayerEventKind::Private(
                    PrivateEventKind::HoleCards {
                        seat,
                        cards: *cards,
                    },
                )));
            }
        }
        result
    }
}

#[derive(Clone)]
struct Player {
    start_stack: Chips,
    stack: Chips,
    rebuy_total: Chips,
    ledger_total: i64,
    street_paid: Chips,
    hand_paid: Chips,
    folded: bool,
    acted: bool,
    last_action_bet: Chips,
    pending: bool,
    cards: Option<[Card; 2]>,
    shown: bool,
    rank: Option<usize>,
}

impl Player {
    fn new(stack: Chips) -> Self {
        Self {
            start_stack: stack,
            stack,
            rebuy_total: 0,
            ledger_total: i64::from(stack),
            street_paid: 0,
            hand_paid: 0,
            folded: false,
            acted: false,
            last_action_bet: 0,
            pending: false,
            cards: None,
            shown: false,
            rank: None,
        }
    }

    fn active(&self) -> bool {
        self.start_stack > 0 && !self.folded
    }

    fn can_bet(&self) -> bool {
        self.active() && self.stack > 0
    }

    fn pay(&mut self, amount: Chips) {
        self.stack -= amount;
        self.street_paid += amount;
        self.hand_paid += amount;
    }
}

/// All hidden game state, including the deck and RNG, stays behind this interface.
/// Clone captures an exact in-process checkpoint of the last confirmed state.
#[derive(Clone)]
pub struct Game {
    config: GameConfig,
    table_chips: Chips,
    wait_for_host: bool,
    settlement: Option<HandSettlement>,
    rng: ChaCha12Rng,
    players: Vec<Player>,
    hand_id: u64,
    attempt_id: u32,
    button: Seat,
    small_blind: Seat,
    big_blind: Seat,
    street: Street,
    actor: Option<Seat>,
    champion: Option<Seat>,
    current_bet: Chips,
    last_full_raise: Chips,
    deck: Vec<Card>,
    cursor: usize,
    burns: Vec<Card>,
    board: Vec<Card>,
    opening: Transition,
}

impl Game {
    pub fn new(config: &GameConfig, player_count: u8, seed: u64) -> Result<Self, GameError> {
        Self::from_rng(
            config,
            player_count,
            ChaCha12Rng::seed_from_u64(seed),
            false,
        )
    }

    pub fn with_seed(
        config: &GameConfig,
        player_count: u8,
        seed: [u8; 32],
    ) -> Result<Self, GameError> {
        Self::from_rng(config, player_count, ChaCha12Rng::from_seed(seed), false)
    }

    /// A hosted table settles and refills stacks before waiting for the next deal.
    pub fn hosted(
        config: &GameConfig,
        player_count: u8,
        seed: [u8; 32],
    ) -> Result<Self, GameError> {
        Self::from_rng(config, player_count, ChaCha12Rng::from_seed(seed), true)
    }

    fn from_rng(
        config: &GameConfig,
        player_count: u8,
        mut rng: ChaCha12Rng,
        wait_for_host: bool,
    ) -> Result<Self, GameError> {
        config.validate().map_err(|_| GameError::InvalidState)?;
        if !config.player_counts().contains(&player_count) {
            return Err(GameError::InvalidPlayerCount);
        }
        let count = Seat::from(player_count);
        let button = rng.random_range(0..count);
        let small_blind = if count == 2 {
            button
        } else {
            (button + 1) % count
        };
        let mut game = Self {
            config: config.clone(),
            table_chips: Chips::from(player_count) * config.initial_chips,
            wait_for_host,
            settlement: None,
            rng,
            players: vec![Player::new(config.initial_chips); count],
            hand_id: 1,
            attempt_id: 1,
            button,
            small_blind,
            big_blind: (small_blind + 1) % count,
            street: Street::Preflop,
            actor: None,
            champion: None,
            current_bet: config.big_blind,
            last_full_raise: config.big_blind,
            deck: Vec::new(),
            cursor: 0,
            burns: Vec::new(),
            board: Vec::new(),
            opening: Transition::default(),
        };
        let mut transition = Transition::default();
        game.deal_hand(&mut transition)?;
        game.advance(game.big_blind, &mut transition)?;
        game.validate()?;
        game.opening = transition;
        Ok(game)
    }

    pub fn actor(&self) -> Option<Seat> {
        self.actor
    }

    pub fn opening_transition(&self) -> &Transition {
        &self.opening
    }

    pub fn opening_events(&self) -> &[PublicEvent] {
        &self.opening.events
    }

    pub fn awaiting_next_hand(&self) -> bool {
        self.wait_for_host && self.settlement.is_some()
    }

    /// Deal the next hand of a hosted table after settlement.
    pub fn next_hand(&mut self) -> Result<Transition, GameError> {
        if !self.awaiting_next_hand() {
            return Err(GameError::IllegalAction);
        }
        let mut next = self.clone();
        let mut transition = Transition::default();
        next.deal_next_hand(&mut transition)?;
        next.advance(next.big_blind, &mut transition)?;
        next.validate()?;
        *self = next;
        Ok(transition)
    }

    fn emit(&self, transition: &mut Transition, kind: PublicEventKind) {
        transition.events.push(PublicEvent {
            hand_id: self.hand_id,
            attempt_id: self.attempt_id,
            street: self.street,
            kind,
        });
    }

    fn after(&self, seat: Seat, predicate: impl Fn(&Player) -> bool) -> Option<Seat> {
        let n = self.players.len();
        (1..=n)
            .map(|offset| (seat + offset) % n)
            .find(|&index| predicate(&self.players[index]))
    }

    fn draw(&mut self) -> Result<Card, GameError> {
        let card = *self.deck.get(self.cursor).ok_or(GameError::InvalidState)?;
        self.cursor += 1;
        Ok(card)
    }

    fn deal_hand(&mut self, transition: &mut Transition) -> Result<(), GameError> {
        self.deck = shuffled_deck(&mut self.rng);
        self.start_with_current_deck(transition)
    }

    fn deal_next_hand(&mut self, transition: &mut Transition) -> Result<(), GameError> {
        self.move_positions()?;
        self.hand_id += 1;
        self.attempt_id = 1;
        self.deal_hand(transition)
    }

    fn start_with_current_deck(&mut self, transition: &mut Transition) -> Result<(), GameError> {
        self.cursor = 0;
        self.burns.clear();
        self.board.clear();
        self.settlement = None;
        self.actor = None;
        self.street = Street::Preflop;
        self.current_bet = self.config.big_blind;
        self.last_full_raise = self.config.big_blind;
        for player in &mut self.players {
            *player = Player {
                rank: player.rank,
                rebuy_total: player.rebuy_total,
                ledger_total: player.ledger_total,
                ..Player::new(player.stack)
            };
        }
        for (seat, blind) in [
            (self.small_blind, self.config.small_blind),
            (self.big_blind, self.config.big_blind),
        ] {
            let player = &mut self.players[seat];
            player.pay(blind.min(player.stack));
        }
        let count = self.players.len();
        let order: Vec<Seat> = (1..=count)
            .map(|i| (self.button + i) % count)
            .filter(|&i| self.players[i].active())
            .collect();
        let first: Vec<Card> = (0..order.len())
            .map(|_| self.draw())
            .collect::<Result<_, _>>()?;
        for (seat, card) in order.into_iter().zip(first) {
            let second = self.draw()?;
            self.players[seat].cards = Some([card, second]);
        }
        for player in &mut self.players {
            player.pending = player.can_bet();
        }
        self.emit(
            transition,
            PublicEventKind::HandStarted {
                ruleset_id: RULESET_ID.to_owned(),
                button: self.button,
                small_blind: self.small_blind,
                big_blind: self.big_blind,
                seats: self
                    .players
                    .iter()
                    .enumerate()
                    .map(|(seat, p)| StartingSeat {
                        seat,
                        start_stack: p.start_stack,
                        blind_paid: p.street_paid,
                    })
                    .collect(),
            },
        );
        transition.private_deals.push(PrivateDeal {
            after_public_event: transition.events.len() - 1,
            cards: self.players.iter().map(|p| p.cards).collect(),
        });
        Ok(())
    }

    fn to_call(&self, seat: Seat) -> Chips {
        self.current_bet
            .saturating_sub(self.players[seat].street_paid)
    }

    pub fn legal_actions(&self, seat: Seat) -> Vec<ActionSpec> {
        if self.actor != Some(seat) {
            return Vec::new();
        }
        let p = &self.players[seat];
        let to_call = self.to_call(seat);
        let mut actions = if to_call == 0 {
            vec![ActionSpec::Check]
        } else {
            vec![
                ActionSpec::Fold,
                ActionSpec::Call {
                    amount: to_call.min(p.stack),
                },
            ]
        };
        let raise_right =
            !p.acted || self.current_bet.saturating_sub(p.last_action_bet) >= self.last_full_raise;
        let has_opponent = self
            .players
            .iter()
            .enumerate()
            .any(|(i, other)| i != seat && other.can_bet());
        let max_to = p.street_paid + p.stack;
        let can_raise = raise_right && has_opponent && max_to > self.current_bet;
        if can_raise {
            // If too short for a full raise, the only legal target is the player's whole stack.
            let min_to = (self.current_bet + self.last_full_raise).min(max_to);
            actions.push(if self.current_bet == 0 {
                ActionSpec::BetTo { min_to, max_to }
            } else {
                ActionSpec::RaiseTo { min_to, max_to }
            });
        }
        if can_raise || p.stack <= to_call {
            actions.push(ActionSpec::AllIn { amount: p.stack });
        }
        actions
    }

    pub fn observation(&self, viewer: Seat) -> PlayerView {
        let seats = self
            .players
            .iter()
            .enumerate()
            .map(|(seat, p)| SeatView {
                seat,
                start_stack: p.start_stack,
                stack: p.stack,
                rebuy_total: p.rebuy_total,
                total_chips: p.ledger_total,
                street_paid: p.street_paid,
                hand_paid: p.hand_paid,
                folded: p.folded,
                all_in: p.active() && p.stack == 0 && self.settlement.is_none(),
                rank: p.rank,
                hole_cards: if seat == viewer || p.shown {
                    p.cards
                } else {
                    None
                },
            })
            .collect();
        PlayerView {
            ruleset_id: RULESET_ID.to_owned(),
            hand_id: self.hand_id,
            attempt_id: self.attempt_id,
            street: self.street,
            actor: self.actor,
            champion: self.champion,
            button: self.button,
            small_blind: self.small_blind,
            big_blind: self.big_blind,
            current_bet: self.current_bet,
            last_full_raise: self.last_full_raise,
            pot: if self.settlement.is_some() {
                0
            } else {
                self.players.iter().map(|p| p.hand_paid).sum()
            },
            board: self.board.clone(),
            seats,
            legal_actions: self.legal_actions(viewer),
            settlement: self.settlement.clone(),
        }
    }

    pub fn step(&mut self, seat: Seat, action: Action) -> Result<Transition, GameError> {
        self.submit(seat, action, false)
    }

    pub fn timeout(&mut self) -> Result<Transition, GameError> {
        let seat = self.actor.ok_or(GameError::Finished)?;
        let action = if self.to_call(seat) == 0 {
            Action::Check
        } else {
            Action::Fold
        };
        self.submit(seat, action, true)
    }

    fn submit(
        &mut self,
        seat: Seat,
        action: Action,
        timed_out: bool,
    ) -> Result<Transition, GameError> {
        if self.settlement.is_some() {
            return Err(GameError::Finished);
        }
        self.validate()?;
        if self.actor != Some(seat) {
            return Err(GameError::NotYourTurn);
        }
        if !self.legal_actions(seat).iter().any(|s| s.accepts(action)) {
            return Err(GameError::IllegalAction);
        }
        let mut next = self.clone();
        let mut transition = Transition::default();
        next.apply_action(seat, action, timed_out, &mut transition);
        next.advance(seat, &mut transition)?;
        next.validate()?;
        *self = next;
        Ok(transition)
    }

    fn apply_action(
        &mut self,
        seat: Seat,
        action: Action,
        timed_out: bool,
        transition: &mut Transition,
    ) {
        let to_call = self.to_call(seat);
        let player = &mut self.players[seat];
        let amount = match action {
            Action::Fold => {
                player.folded = true;
                0
            }
            Action::Check => 0,
            Action::Call => to_call.min(player.stack),
            Action::BetTo { amount } | Action::RaiseTo { amount } => amount - player.street_paid,
            Action::AllIn => player.stack,
        };
        player.pay(amount);
        let raised = player.street_paid > self.current_bet;
        if raised {
            let increase = player.street_paid - self.current_bet;
            if increase >= self.last_full_raise {
                self.last_full_raise = increase;
            }
            self.current_bet = player.street_paid;
        }
        player.pending = false;
        player.acted = true;
        player.last_action_bet = self.current_bet;
        let event = PublicEventKind::ActionTaken {
            seat,
            action,
            timed_out,
            paid: amount,
            street_paid: player.street_paid,
            hand_paid: player.hand_paid,
            stack: player.stack,
            current_bet: self.current_bet,
            last_full_raise: self.last_full_raise,
        };
        if raised {
            for (i, p) in self.players.iter_mut().enumerate() {
                p.pending = i != seat && p.can_bet();
            }
        }
        self.emit(transition, event);
    }

    /// Drain forced transitions until a decision, a hosted settlement, or a champion.
    fn advance(&mut self, mut after: Seat, transition: &mut Transition) -> Result<(), GameError> {
        self.actor = None;
        loop {
            let remaining = self.players.iter().filter(|p| p.active()).count();
            let funded = self.players.iter().filter(|p| p.can_bet()).count();
            match (remaining, funded) {
                (0, _) => return Err(GameError::InvalidState),
                (1, _) => {
                    self.refund(transition)?;
                    self.finish_hand(false, transition)?;
                }
                (_, 0 | 1) => {
                    if let Some(only) = self.players.iter().position(Player::can_bet) {
                        // With no opponent able to respond, match actual street chips
                        // (including folded money), even when the big blind was short.
                        self.current_bet = self
                            .players
                            .iter()
                            .enumerate()
                            .filter(|(seat, _)| *seat != only)
                            .map(|(_, player)| player.street_paid)
                            .max()
                            .unwrap_or_default();
                        if self.to_call(only) > 0 {
                            self.actor = Some(only);
                            return Ok(());
                        }
                    }
                    self.refund(transition)?;
                    self.reveal(transition)?;
                    while self.street != Street::River {
                        self.deal_street(transition)?;
                    }
                    self.finish_hand(true, transition)?;
                }
                _ => {
                    if let Some(next) = self.after(after, |p| p.can_bet() && p.pending) {
                        self.actor = Some(next);
                        return Ok(());
                    }
                    self.refund(transition)?;
                    if self.street != Street::River {
                        self.deal_street(transition)?;
                        after = self.button;
                        continue;
                    }
                    self.reveal(transition)?;
                    self.finish_hand(true, transition)?;
                }
            }
            if self.wait_for_host || self.champion.is_some() {
                return Ok(());
            }
            self.deal_next_hand(transition)?;
            after = self.big_blind;
        }
    }

    fn refund(&mut self, transition: &mut Transition) -> Result<(), GameError> {
        let paid: Vec<Chips> = self.players.iter().map(|p| p.street_paid).collect();
        if let Some((seat, amount)) = uncalled_refund(&paid) {
            let player = &mut self.players[seat];
            if !player.active() {
                return Err(GameError::InvalidState);
            }
            player.street_paid -= amount;
            player.hand_paid -= amount;
            player.stack += amount;
            self.emit(transition, PublicEventKind::Refund { seat, amount });
        }
        Ok(())
    }

    fn deal_street(&mut self, transition: &mut Transition) -> Result<(), GameError> {
        let (next, count) = match self.street {
            Street::Preflop => (Street::Flop, 3),
            Street::Flop => (Street::Turn, 1),
            Street::Turn => (Street::River, 1),
            _ => return Err(GameError::InvalidState),
        };
        let burned = self.draw()?;
        self.burns.push(burned);
        let cards: Vec<Card> = (0..count).map(|_| self.draw()).collect::<Result<_, _>>()?;
        self.board.extend_from_slice(&cards);
        self.street = next;
        self.current_bet = 0;
        self.last_full_raise = self.config.big_blind;
        for p in &mut self.players {
            p.street_paid = 0;
            p.acted = false;
            p.last_action_bet = 0;
            p.pending = p.can_bet();
        }
        self.emit(transition, PublicEventKind::BoardDealt { cards });
        Ok(())
    }

    fn reveal(&mut self, transition: &mut Transition) -> Result<(), GameError> {
        let mut players = Vec::new();
        for (seat, p) in self
            .players
            .iter_mut()
            .enumerate()
            .filter(|(_, p)| p.active())
        {
            let cards = p.cards.ok_or(GameError::InvalidState)?;
            p.shown = true;
            players.push(RevealedCards { seat, cards });
        }
        self.emit(transition, PublicEventKind::CardsRevealed { players });
        Ok(())
    }

    fn finish_hand(
        &mut self,
        at_showdown: bool,
        transition: &mut Transition,
    ) -> Result<(), GameError> {
        let mut ranks = vec![None; self.players.len()];
        let mut showdown = Vec::new();
        if at_showdown {
            self.street = Street::Showdown;
            for (seat, p) in self.players.iter().enumerate().filter(|(_, p)| p.active()) {
                if !p.shown {
                    return Err(GameError::InvalidState);
                }
                let mut seven = self.board.clone();
                seven.extend(p.cards.ok_or(GameError::InvalidState)?);
                let best_hand = evaluate_best(&seven).map_err(|_| GameError::InvalidState)?;
                ranks[seat] = Some(best_hand.rank);
                showdown.push(ShowdownResult {
                    seat,
                    place: 0,
                    best_hand,
                });
            }
            showdown.sort_by_key(|result| Reverse(result.best_hand.rank));
            let mut previous = None;
            let mut place = 0;
            for (index, result) in showdown.iter_mut().enumerate() {
                if previous != Some(result.best_hand.rank) {
                    place = index + 1;
                    previous = Some(result.best_hand.rank);
                }
                result.place = place;
            }
        }
        let paid: Vec<Chips> = self.players.iter().map(|p| p.hand_paid).collect();
        let folded: Vec<bool> = self.players.iter().map(|p| !p.active()).collect();
        let pots =
            settle(&paid, &folded, &ranks, self.button).map_err(|_| GameError::InvalidState)?;
        for pot in &pots {
            for payout in &pot.payouts {
                self.players[payout.seat].stack += payout.amount;
            }
        }
        let before: Chips = self.players.iter().map(|player| player.start_stack).sum();
        let after: Chips = self.players.iter().map(|player| player.stack).sum();
        if before != after {
            return Err(GameError::InvalidState);
        }
        if !self.wait_for_host {
            self.rank_players();
        }
        let results = self
            .players
            .iter()
            .enumerate()
            .map(|(seat, p)| SeatResult {
                seat,
                start_stack: p.start_stack,
                end_stack: p.stack,
                hand_paid: p.hand_paid,
                net_change: i64::from(p.stack) - i64::from(p.start_stack),
                rank: p.rank,
            })
            .collect();
        let settlement = HandSettlement {
            pots,
            results,
            champion: self.champion,
            showdown,
        };
        self.emit(transition, PublicEventKind::HandSettled(settlement.clone()));
        self.settlement = Some(settlement);
        self.record_chip_balances()?;
        Ok(())
    }

    fn record_chip_balances(&mut self) -> Result<(), GameError> {
        for player in &mut self.players {
            if self.wait_for_host && player.stack == 0 {
                let refill = self.config.initial_chips;
                self.table_chips = self
                    .table_chips
                    .checked_add(refill)
                    .ok_or(GameError::InvalidState)?;
                player.stack = refill;
                player.rebuy_total += refill;
            }
            player.ledger_total = i64::from(player.stack) - i64::from(player.rebuy_total);
        }
        Ok(())
    }

    fn rank_players(&mut self) {
        let survivors = self.players.iter().filter(|p| p.stack > 0).count();
        let busted: Vec<Chips> = self
            .players
            .iter()
            .filter(|p| p.start_stack > 0 && p.stack == 0)
            .map(|p| p.start_stack)
            .collect();
        for (seat, p) in self.players.iter_mut().enumerate() {
            if p.stack == 0 && p.start_stack > 0 {
                p.rank = Some(
                    survivors
                        + 1
                        + busted
                            .iter()
                            .filter(|&&start| start > p.start_stack)
                            .count(),
                );
            } else if survivors == 1 && p.stack > 0 {
                p.rank = Some(1);
                self.champion = Some(seat);
            }
        }
    }

    fn move_positions(&mut self) -> Result<(), GameError> {
        let next = self
            .after(self.big_blind, |p| p.stack > 0)
            .ok_or(GameError::InvalidState)?;
        if self.players.iter().filter(|p| p.stack > 0).count() == 2 {
            self.button = self
                .after(next, |p| p.stack > 0)
                .ok_or(GameError::InvalidState)?;
            self.small_blind = self.button;
        } else {
            self.button = self.small_blind;
            self.small_blind = self.big_blind;
        }
        self.big_blind = next;
        Ok(())
    }

    /// Void the current attempt, return all seats to their pre-blind stacks,
    /// and redeal at the same positions. The failed attempt remains in history.
    pub fn void_hand(&mut self, reason: &str) -> Result<Transition, GameError> {
        if self.settlement.is_some() {
            return Err(GameError::Finished);
        }
        let mut next = self.clone();
        let mut transition = Transition::default();
        next.emit(
            &mut transition,
            PublicEventKind::HandVoided {
                reason: reason.to_owned(),
                restored_stacks: next.players.iter().map(|p| p.start_stack).collect(),
            },
        );
        for p in &mut next.players {
            p.stack = p.start_stack;
        }
        next.attempt_id += 1;
        next.deal_hand(&mut transition)?;
        next.advance(next.big_blind, &mut transition)?;
        next.validate()?;
        *self = next;
        Ok(transition)
    }

    /// Verify a confirmed decision or terminal state before publishing it.
    pub fn validate(&self) -> Result<(), GameError> {
        let board_count = match self.street {
            Street::Preflop => 0,
            Street::Flop => 3,
            Street::Turn => 4,
            Street::River | Street::Showdown => 5,
        };
        if self.board.len() != board_count
            || self.deck.len() != 52
            || self
                .deck
                .iter()
                .enumerate()
                .any(|(i, card)| self.deck[..i].contains(card))
        {
            return Err(GameError::InvalidState);
        }
        self.validate_deal_order()?;
        let initial: Chips = self.players.iter().map(|p| p.start_stack).sum();
        let stacks: Chips = self.players.iter().map(|p| p.stack).sum();
        if self.settlement.is_some() {
            if self.actor.is_some()
                || stacks != self.table_chips
                || (!self.wait_for_host && self.players.iter().filter(|p| p.stack > 0).count() != 1)
            {
                return Err(GameError::InvalidState);
            }
        } else {
            let seat = self.actor.ok_or(GameError::InvalidState)?;
            if initial != self.table_chips
                || !self.players.get(seat).is_some_and(Player::can_bet)
                || self
                    .players
                    .iter()
                    .any(|p| p.stack + p.hand_paid != p.start_stack || p.street_paid > p.hand_paid)
            {
                return Err(GameError::InvalidState);
            }
        }
        Ok(())
    }

    fn validate_deal_order(&self) -> Result<(), GameError> {
        let n = self.players.len();
        let order: Vec<Seat> = (1..=n)
            .map(|i| (self.button + i) % n)
            .filter(|&i| self.players[i].start_stack > 0)
            .collect();
        if self
            .players
            .iter()
            .any(|p| p.cards.is_some() != (p.start_stack > 0))
        {
            return Err(GameError::InvalidState);
        }
        for (i, &seat) in order.iter().enumerate() {
            if self.players[seat].cards != Some([self.deck[i], self.deck[i + order.len()]]) {
                return Err(GameError::InvalidState);
            }
        }
        let mut cursor = order.len() * 2;
        let mut board_index = 0;
        for (i, &burn) in self.burns.iter().enumerate() {
            let count = if i == 0 { 3 } else { 1 };
            if self.deck.get(cursor) != Some(&burn)
                || self.deck.get(cursor + 1..cursor + 1 + count)
                    != self.board.get(board_index..board_index + count)
            {
                return Err(GameError::InvalidState);
            }
            cursor += 1 + count;
            board_index += count;
        }
        if cursor != self.cursor || board_index != self.board.len() {
            return Err(GameError::InvalidState);
        }
        Ok(())
    }
}
