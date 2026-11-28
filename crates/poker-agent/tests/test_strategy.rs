mod common;
use common::*;
use poker_agent::choose;
use poker_core::{Action, ActionSpec, Game, Street};
use std::time::Instant;
#[test]
fn test_strong_value_and_weak_hand_do_not_shove() {
    let v = view("As Ad", "Ah 8c 2d");
    assert!(matches!(
        choose(&v, &config()),
        Some(Action::BetTo { amount: 150 })
    ));
    let v = view("7s 2d", "Ah Kc Qd");
    assert_eq!(choose(&v, &config()), Some(Action::Check));
}
#[test]
fn test_price_changes_call_to_fold() {
    let mut v = view("9s 7d", "Ah 8c 2d 4s 9h");
    v.current_bet = 20;
    v.pot = 220;
    v.seats[1].street_paid = 20;
    v.seats[1].hand_paid += 20;
    v.legal_actions = vec![ActionSpec::Fold, ActionSpec::Call { amount: 20 }];
    assert_eq!(choose(&v, &config()), Some(Action::Call));
    v.current_bet = 4000;
    v.pot = 4200;
    v.seats[1].street_paid = 4000;
    v.seats[1].hand_paid = 4100;
    // A weak pair must not call off its stack just because random opponents look weak.
    v.seats[0].hole_cards = Some(["9s".parse().unwrap(), "7d".parse().unwrap()]);
    v.legal_actions = vec![
        ActionSpec::Fold,
        ActionSpec::Call { amount: 4000 },
        ActionSpec::AllIn { amount: 4000 },
    ];
    assert_eq!(choose(&v, &config()), Some(Action::Fold));
}
#[test]
fn test_semi_bluff_conditions_and_sizing() {
    let v = view("Ah Qh", "7h 2h Jc");
    assert_eq!(choose(&v, &config()), Some(Action::BetTo { amount: 100 }));
    let mut out = v.clone();
    out.button = 1;
    assert_eq!(choose(&out, &config()), Some(Action::Check));
    let mut all_in = v.clone();
    all_in.seats[1].all_in = true;
    all_in.seats[1].stack = 0;
    all_in.legal_actions = vec![ActionSpec::Check];
    assert_eq!(choose(&all_in, &config()), Some(Action::Check));
    let weak = view("Ah Qd", "7h 2h Jc");
    assert_eq!(choose(&weak, &config()), Some(Action::Check));
}
#[test]
fn test_all_in_gate_and_calling_nuts() {
    let mut v = view("As Ks", "Qs Js Ts 2d 3c");
    assert_eq!(choose(&v, &config()), Some(Action::AllIn));
    v.current_bet = 4000;
    v.seats[1].hand_paid = 4100;
    v.pot = 4200;
    v.legal_actions = vec![ActionSpec::Fold, ActionSpec::Call { amount: 4000 }];
    assert_eq!(choose(&v, &config()), Some(Action::Call));
    let mut weak = view("7s 2d", "Ah Kc Qd");
    weak.seats[0].stack = 20;
    weak.legal_actions = vec![
        ActionSpec::Check,
        ActionSpec::BetTo {
            min_to: 20,
            max_to: 20,
        },
        ActionSpec::AllIn { amount: 20 },
    ];
    assert_eq!(choose(&weak, &config()), Some(Action::Check));
}
#[test]
#[ignore = "manual timing in release mode"]
fn test_decision_timing() {
    let c = config();
    for count in [2, 5, 8] {
        let game = Game::new(&c, count, 10).unwrap();
        let seat = game.actor().unwrap();
        let mut v = game.observation(seat);
        v.seats[seat].hole_cards = Some(["As".parse().unwrap(), "Ad".parse().unwrap()]);
        // Clear other hidden cards; use distinct public boards for representative streets.
        for board in ["", "2h 7c Td", "2h 7c Td Js", "2h 7c Td Js 4d"] {
            v.board = board
                .split_whitespace()
                .map(|s| s.parse().unwrap())
                .collect();
            v.street = match v.board.len() {
                0 => Street::Preflop,
                3 => Street::Flop,
                4 => Street::Turn,
                _ => Street::River,
            };
            let decision_start = Instant::now();
            for _ in 0..10 {
                std::hint::black_box(choose(&v, &c));
            }
            eprintln!(
                "players={count} board={} decision_mean_ms={:.2}",
                v.board.len(),
                decision_start.elapsed().as_secs_f64() * 100.0
            );
        }
    }
}

#[test]
fn test_preflop_range_price_and_controlled_raise() {
    let mut v = view("As Ad", "");
    v.current_bet = 20;
    v.seats[1].street_paid = 20;
    v.seats[0].hand_paid = 0;
    v.seats[1].hand_paid = 20;
    v.pot = 20;
    v.legal_actions = vec![
        ActionSpec::Fold,
        ActionSpec::Call { amount: 20 },
        ActionSpec::RaiseTo {
            min_to: 40,
            max_to: 4000,
        },
        ActionSpec::AllIn { amount: 4000 },
    ];
    assert_eq!(choose(&v, &config()), Some(Action::RaiseTo { amount: 60 }));
    v.seats[0].hole_cards = Some(["8s".parse().unwrap(), "8d".parse().unwrap()]);
    v.current_bet = 40;
    v.seats[1].hand_paid = 40;
    v.pot = 40;
    v.legal_actions = vec![ActionSpec::Fold, ActionSpec::Call { amount: 40 }];
    assert_eq!(choose(&v, &config()), Some(Action::Call));
    v.current_bet = 4000;
    v.seats[1].hand_paid = 4000;
    v.pot = 4000;
    v.legal_actions = vec![ActionSpec::Fold, ActionSpec::Call { amount: 4000 }];
    assert_eq!(choose(&v, &config()), Some(Action::Fold));
}
#[test]
fn test_strong_draw_can_call_short_all_in_without_fold_equity() {
    let mut v = view("Ah Qh", "7h 2h Jc");
    v.seats[0].stack = 50;
    v.seats[0].hand_paid = 500;
    v.seats[1].hand_paid = 550;
    v.seats[1].stack = 0;
    v.seats[1].all_in = true;
    v.pot = 1050;
    v.current_bet = 50;
    v.legal_actions = vec![
        ActionSpec::Fold,
        ActionSpec::Call { amount: 50 },
        ActionSpec::AllIn { amount: 50 },
    ];
    assert_eq!(choose(&v, &config()), Some(Action::Call));
}
#[test]
fn test_extraction_baseline() {
    let c = config();
    let mut trace = String::new();
    for count in [2, 5, 8] {
        for seed in 0..5 {
            let mut game = Game::hosted(&c, count, [seed; 32]).unwrap();
            for turn in 0..300 {
                let Some(seat) = game.actor() else {
                    break;
                };
                let action = choose(&game.observation(seat), &c).unwrap();
                assert_eq!(Some(action), choose(&game.observation(seat), &c));
                trace.push_str(&format!("{count} {seed} {turn} {seat} {action:?}\n"));
                game.step(seat, action).unwrap();
                assert!(turn < 299);
            }
            assert!(game.actor().is_none());
        }
    }
    assert_eq!(trace, include_str!("fixtures/seeded_actions.txt"));
}

#[test]
fn test_position_ranges_and_free_check() {
    let mut v = view("8s 7s", "");
    for seat in 2..6 {
        let mut s = v.seats[1].clone();
        s.seat = seat;
        v.seats.push(s);
    }
    v.current_bet = 20;
    v.seats[2].street_paid = 20;
    v.small_blind = 1;
    v.big_blind = 2;
    v.button = 0;
    v.legal_actions = vec![
        ActionSpec::Fold,
        ActionSpec::Call { amount: 20 },
        ActionSpec::RaiseTo {
            min_to: 40,
            max_to: 4000,
        },
    ];
    assert_eq!(choose(&v, &config()), Some(Action::RaiseTo { amount: 60 }));
    // Same cards and price, now first to act rather than on the button.
    v.button = 3;
    v.small_blind = 4;
    v.big_blind = 5;
    assert_eq!(choose(&v, &config()), Some(Action::Fold));
    v.current_bet = 0;
    v.legal_actions = vec![ActionSpec::Check];
    assert_eq!(choose(&v, &config()), Some(Action::Check));
}

#[test]
fn test_draw_restrictions_through_choose() {
    let mut v = view("8h 9d", "6s 7c Kd");
    assert_eq!(choose(&v, &config()), Some(Action::BetTo { amount: 100 }));
    let gutshot = view("8h Td", "6s 7c Kd");
    assert_eq!(choose(&gutshot, &config()), Some(Action::Check));
    v.board = "6s 7c Kd 2h 3c"
        .split_whitespace()
        .map(|s| s.parse().unwrap())
        .collect();
    v.street = Street::River;
    assert_eq!(choose(&v, &config()), Some(Action::Check));
    let mut multi = view("Ah Qh", "7h 2h Jc");
    for seat in 2..4 {
        let mut s = multi.seats[1].clone();
        s.seat = seat;
        multi.seats.push(s);
    }
    assert_eq!(choose(&multi, &config()), Some(Action::Check));
}

#[test]
fn test_no_action_return_contract() {
    let v = view("As Ad", "");
    let mut missing_actor = v.clone();
    missing_actor.actor = None;
    assert_eq!(choose(&missing_actor, &config()), None);
    let mut missing_hand = v.clone();
    missing_hand.seats[0].hole_cards = None;
    assert_eq!(choose(&missing_hand, &config()), None);
    let mut no_actions = v.clone();
    no_actions.legal_actions.clear();
    assert_eq!(choose(&no_actions, &config()), None);
    let mut bad_actor = v;
    bad_actor.actor = Some(9);
    assert_eq!(choose(&bad_actor, &config()), None);
}

#[test]
fn test_minimum_bet_cannot_force_an_all_in() {
    let mut v = view("As Ad", "Ah 8c 2d");
    v.legal_actions = vec![
        ActionSpec::Check,
        ActionSpec::BetTo {
            min_to: 4000,
            max_to: 4000,
        },
        ActionSpec::AllIn { amount: 4000 },
    ];
    assert_eq!(choose(&v, &config()), Some(Action::Check));
}
