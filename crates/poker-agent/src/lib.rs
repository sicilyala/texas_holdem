//! Basic position/range policy. See docs/plan/bot_strategy.md for parameters and limits.
use poker_core::cards::{Card, ordered_deck};
use poker_core::hand_eval::{HandRank, evaluate};
use poker_core::{Action, ActionSpec, Chips, GameConfig, PlayerView, SeatView, Street};
use rand::{Rng, SeedableRng, rngs::StdRng};

const SAMPLES: usize = 384;

/// Choose one action for the current actor's engine-generated observation.
///
/// `view` must come from `Game::observation(actor)` and `config` from that game.
/// Seats, cards, street, and legal actions must satisfy the core engine's invariants.
/// The caller owns hidden-card filtering: all cards exposed in `view` may be used.
/// This synchronous function performs no I/O and does not mutate game state.
///
/// Returns `None` if the actor is absent/out of bounds, its hole cards are missing,
/// or no legal actions are available. Other malformed observations are unsupported.
/// For a valid acting observation, the result can be submitted to `Game::step`.
///
/// Sampling uses a fixed seed and a bounded 384-sample budget. Identical inputs
/// produce identical actions with the locked dependencies; this is not a promise
/// of stable output across dependency or strategy versions. Timing is documented
/// in `docs/plan/bot_strategy.md`.
pub fn choose(view: &PlayerView, config: &GameConfig) -> Option<Action> {
    // Fixed public seed makes retries reproducible without consulting the real deck.
    choose_with_rng(view, config, &mut StdRng::seed_from_u64(0x504f4b4552))
}

fn choose_with_rng<R: Rng + ?Sized>(v: &PlayerView, c: &GameConfig, rng: &mut R) -> Option<Action> {
    let hero = v.seats.get(v.actor?)?;
    let hole = hero.hole_cards?;
    if v.legal_actions.is_empty() {
        return None;
    }
    let pre = v.street == Street::Preflop;
    let late = late_position(v, hero.seat);
    let tier = preflop_tier(hole, late);
    let call = v
        .current_bet
        .saturating_sub(hero.street_paid)
        .min(hero.stack);
    let raised = v.current_bet > c.big_blind;
    let continue_range = tier >= if raised { 2 } else { 1 };
    let passive = || {
        if v.legal_actions.contains(&ActionSpec::Check) {
            Some(Action::Check)
        } else {
            Some(Action::Fold)
        }
    };
    if pre && !continue_range {
        return passive();
    }

    let estimate = estimate(v, hero, call, SAMPLES, rng);
    let price = call as f64 / estimate.contestable.max(1) as f64;
    let commitment = call as f64 / hero.stack.max(1) as f64;
    let margin = if commitment >= 0.5 { 0.15 } else { 0.06 };
    let mut can_call =
        call == 0 || estimate.return_chips >= call as f64 + margin * estimate.contestable as f64;
    let rank = if pre {
        None
    } else {
        let mut cards = v.board.clone();
        cards.extend(hole);
        evaluate(&cards).ok()
    };
    // Board-only combinations do not count as a private value advantage.
    let improves_board = v.board.len() < 5 || rank > evaluate(&v.board).ok();
    let made = rank.is_some_and(|r| private_made(r, hole)) && improves_board;
    let strong = if pre {
        tier >= 4
    } else {
        made && rank.is_some_and(|r| r.category >= 3) && estimate.equity >= 0.80
    };
    let effective = v
        .seats
        .iter()
        .filter(|s| s.seat != hero.seat && !s.folded && s.start_stack > 0)
        .map(|s| (s.stack + s.street_paid).saturating_sub(hero.street_paid))
        .max()
        .unwrap_or(0)
        .min(hero.stack);
    let short = effective <= 10 * c.big_blind || effective <= v.pot;
    let shove = strong
        && estimate.equity >= if pre { 0.72 } else { 0.85 }
        && (short || (rank.is_some_and(|r| r.category >= 7) && estimate.equity >= 0.97));
    // High commitment needs a real private value advantage or a strong draw.
    // A random-opponent equity estimate alone is too optimistic against large bets.
    if commitment >= 0.5 {
        let quality = if pre {
            tier >= 3
        } else {
            (made && rank.is_some_and(|r| r.category >= 2))
                || (strong_draw(v, hole) && estimate.equity >= price + 0.20)
        };
        can_call &= quality;
    }
    let value = if pre {
        tier >= if raised { 3 } else { 1 }
    } else {
        made && estimate.equity >= if call > 0 { 0.78 } else { 0.62 }
    };
    let semi = !pre
        && semi_bluff(v, hero, hole)
        && estimate.equity >= 0.38
        && (call == 0 || (can_call && price <= 0.20));
    if value || semi {
        let limpers = v
            .seats
            .iter()
            .filter(|s| {
                s.seat != hero.seat
                    && !s.folded
                    && s.street_paid == c.big_blind
                    && s.seat != v.big_blind
            })
            .count() as Chips;
        let target = if pre {
            if raised {
                v.current_bet.saturating_mul(3)
            } else {
                (3 + limpers) * c.big_blind
            }
        } else if call > 0 {
            v.current_bet + (v.pot + call) / 2
        } else {
            hero.street_paid
                + if estimate.equity >= 0.85 && value {
                    v.pot * 3 / 4
                } else {
                    v.pot / 2
                }
        };
        if let Some(action) = aggression(v, hero, target, shove, semi && !value) {
            return Some(action);
        }
    }
    if can_call && call > 0 {
        return Some(Action::Call);
    }
    passive()
}

fn private_made(rank: HandRank, hole: [Card; 2]) -> bool {
    match rank.category {
        0 => false,
        1 | 3 | 7 => hole.iter().any(|h| h.rank() == rank.tiebreak[0]),
        2 | 6 => hole
            .iter()
            .any(|h| h.rank() == rank.tiebreak[0] || h.rank() == rank.tiebreak[1]),
        _ => true,
    }
}

fn aggression(
    v: &PlayerView,
    hero: &SeatView,
    target: Chips,
    shove: bool,
    semi: bool,
) -> Option<Action> {
    let max = hero.street_paid + hero.stack;
    if shove
        && !semi
        && v.legal_actions
            .iter()
            .any(|a| matches!(a, ActionSpec::AllIn { .. }))
    {
        return Some(Action::AllIn);
    }
    for spec in &v.legal_actions {
        let (min, limit, bet) = match *spec {
            ActionSpec::BetTo { min_to, max_to } => (min_to, max_to, true),
            ActionSpec::RaiseTo { min_to, max_to } => (min_to, max_to, false),
            _ => continue,
        };
        let amount = target.clamp(min, limit);
        // Never let clamping or a minimum raise bypass commitment/all-in rules.
        if amount == max {
            return None;
        }
        let added = amount.saturating_sub(hero.street_paid);
        let cap = if semi { hero.stack / 4 } else { hero.stack / 2 };
        if added > cap {
            return None;
        }
        return Some(if bet {
            Action::BetTo { amount }
        } else {
            Action::RaiseTo { amount }
        });
    }
    None
}

fn late_position(v: &PlayerView, seat: usize) -> bool {
    let n = v.seats.len();
    if v.street == Street::Preflop {
        let order: Vec<_> = (1..=n)
            .map(|i| (v.big_blind + i) % n)
            .filter(|&i| v.seats[i].start_stack > 0)
            .collect();
        if order.len() == 2 {
            return seat == v.button;
        }
        let non_blinds: Vec<_> = order
            .into_iter()
            .filter(|&s| s != v.small_blind && s != v.big_blind)
            .collect();
        non_blinds
            .iter()
            .position(|&s| s == seat)
            .is_some_and(|i| i + 2 >= non_blinds.len())
    } else {
        (1..=n)
            .map(|i| (v.button + i) % n)
            .rfind(|&i| !v.seats[i].folded && v.seats[i].start_stack > 0 && !v.seats[i].all_in)
            == Some(seat)
    }
}

// 4: premium; 3: value re-raise; 2: continue versus raise; 1: unopened pot only.
fn preflop_tier(h: [Card; 2], late: bool) -> u8 {
    let hi = h[0].rank().max(h[1].rank());
    let lo = h[0].rank().min(h[1].rank());
    let suited = h[0].suit() == h[1].suit();
    if hi == lo && hi >= 12 {
        4
    } else if (hi == lo && hi >= 10) || (hi == 14 && lo == 13) {
        3
    } else if (hi == lo && hi >= 7) || (hi == 14 && lo >= 11) || (suited && hi == 13 && lo >= 11) {
        2
    } else if hi == lo
        || (suited && hi == 14)
        || (hi >= 12 && lo >= 10)
        || (late && ((hi == 14 && lo >= 8) || (suited && hi - lo <= 2 && lo >= 5)))
    {
        1
    } else {
        0
    }
}

fn semi_bluff(v: &PlayerView, hero: &SeatView, hole: [Card; 2]) -> bool {
    let opponents: Vec<_> = v
        .seats
        .iter()
        .filter(|s| s.seat != hero.seat && !s.folded && s.start_stack > 0)
        .collect();
    if !matches!(v.street, Street::Flop | Street::Turn)
        || opponents.len() > 2
        || !opponents.iter().any(|s| !s.all_in)
        || !late_position(v, hero.seat)
    {
        return false;
    }
    strong_draw(v, hole)
}

fn strong_draw(v: &PlayerView, hole: [Card; 2]) -> bool {
    if !matches!(v.street, Street::Flop | Street::Turn) {
        return false;
    }
    let mut cards = v.board.clone();
    cards.extend(hole);
    // Four to a flush, including at least one private card; no already-made flush.
    let flush = hole
        .iter()
        .any(|h| cards.iter().filter(|c| c.suit() == h.suit()).count() == 4);
    // Eight distinct straight-completing cards: excludes gutshots and made straights.
    let mut outs = 0;
    let has = |r: u8| {
        cards
            .iter()
            .any(|c| c.rank() == r || (r == 1 && c.rank() == 14))
    };
    for rank in 2..=14 {
        if has(rank) {
            continue;
        }
        let completes = (1..=10).any(|low| {
            (low..low + 5).all(|r| has(r) || r == rank || (r == 1 && rank == 14))
                && hole
                    .iter()
                    .any(|h| (low..low + 5).contains(&h.rank()) || (low == 1 && h.rank() == 14))
        });
        if completes {
            outs += 4;
        }
    }
    let made_straight = (1..=10).any(|low| (low..low + 5).all(has));
    flush || (!made_straight && outs >= 8)
}

struct Estimate {
    equity: f64,
    return_chips: f64,
    contestable: Chips,
}
struct Layer {
    amount: Chips,
    contenders: Vec<usize>,
}

fn layers(v: &PlayerView, hero: &SeatView, call: Chips) -> Vec<Layer> {
    let paid: Vec<_> = v
        .seats
        .iter()
        .map(|s| s.hand_paid + if s.seat == hero.seat { call } else { 0 })
        .collect();
    let mut levels = paid.clone();
    levels.sort_unstable();
    levels.dedup();
    let mut previous = 0;
    let mut result = Vec::new();
    for level in levels {
        let amount = (level - previous) * paid.iter().filter(|&&p| p >= level).count() as Chips;
        previous = level;
        if amount == 0 || level > paid[hero.seat] {
            continue;
        }
        // A player who can still respond is not assumed to fold for free.
        let contenders = v
            .seats
            .iter()
            .filter(|s| {
                !s.folded
                    && s.start_stack > 0
                    && (paid[s.seat] >= level || (!s.all_in && paid[s.seat] + s.stack >= level))
            })
            .map(|s| s.seat)
            .collect();
        result.push(Layer { amount, contenders });
    }
    result
}

fn share(ranks: &[Option<HandRank>], contenders: &[usize], hero: usize) -> f64 {
    let best = contenders.iter().filter_map(|&i| ranks[i]).max();
    if ranks[hero] != best {
        return 0.0;
    }
    1.0 / contenders.iter().filter(|&&i| ranks[i] == best).count() as f64
}

fn estimate<R: Rng + ?Sized>(
    v: &PlayerView,
    hero: &SeatView,
    call: Chips,
    samples: usize,
    rng: &mut R,
) -> Estimate {
    let known: Vec<_> = v
        .board
        .iter()
        .copied()
        .chain(v.seats.iter().filter_map(|s| s.hole_cards).flatten())
        .collect();
    let mut deck: Vec<_> = ordered_deck()
        .into_iter()
        .filter(|c| !known.contains(c))
        .collect();
    let active: Vec<_> = v
        .seats
        .iter()
        .filter(|s| !s.folded && s.start_stack > 0)
        .map(|s| s.seat)
        .collect();
    let pots = layers(v, hero, call);
    let contestable = pots.iter().map(|l| l.amount).sum();
    let mut equity = 0.0;
    let mut return_chips = 0.0;
    for _ in 0..samples {
        let mut cursor = 0;
        let mut draw = || {
            let i = rng.random_range(cursor..deck.len());
            deck.swap(cursor, i);
            let c = deck[cursor];
            cursor += 1;
            c
        };
        let mut board = v.board.clone();
        while board.len() < 5 {
            board.push(draw());
        }
        let mut ranks = vec![None; v.seats.len()];
        for &seat in &active {
            let hole = v.seats[seat].hole_cards.unwrap_or_else(|| [draw(), draw()]);
            let mut cards = board.clone();
            cards.extend(hole);
            ranks[seat] = Some(evaluate(&cards).expect("sampled cards are distinct"));
        }
        equity += share(&ranks, &active, hero.seat);
        for layer in &pots {
            return_chips += layer.amount as f64 * share(&ranks, &layer.contenders, hero.seat);
        }
    }
    Estimate {
        equity: equity / samples as f64,
        return_chips: return_chips / samples as f64,
        contestable,
    }
}

#[cfg(test)]
#[path = "test_math.rs"]
mod tests;
