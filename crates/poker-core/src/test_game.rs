use super::*;
use crate::cards::ordered_deck;
fn config() -> GameConfig {
    GameConfig::from_json(include_str!("../../../config/game.json")).unwrap()
}
// Historical rule scenarios use explicit stakes, independent of current defaults.
const BIG_BLIND: Chips = 100;
fn fixture(stacks: &[Chips], button: Seat, first_cards: &str) -> (Game, Transition) {
    let mut settings = config();
    settings.small_blind = 50;
    settings.big_blind = BIG_BLIND;
    settings.initial_chips = 10_000;
    fixture_with_config(&settings, stacks, button, first_cards)
}

// Rule §15.4 permits reproducible states from later hands. Fixtures are private
// to these tests. These fixtures explicitly select the historical stakes.
fn fixture_with_config(
    settings: &GameConfig,
    stacks: &[Chips],
    button: Seat,
    first_cards: &str,
) -> (Game, Transition) {
    let mut game = Game::new(settings, stacks.len() as u8, 18).unwrap();
    game.players = stacks.iter().map(|&stack| Player::new(stack)).collect();
    game.button = button;
    game.small_blind = if stacks.len() == 2 {
        button
    } else {
        (button + 1) % stacks.len()
    };
    game.big_blind = (game.small_blind + 1) % stacks.len();
    let prefix: Vec<Card> = first_cards
        .split_whitespace()
        .map(|text| text.parse().unwrap())
        .collect();
    let mut rest = ordered_deck();
    rest.retain(|card| !prefix.contains(card));
    game.deck = prefix;
    game.deck.extend(rest);
    let mut start = Transition::default();
    game.start_with_current_deck(&mut start).unwrap();
    game.advance(game.big_blind, &mut start).unwrap();
    game.validate().unwrap();
    game.opening = start.clone();
    (game, start)
}

fn act(game: &mut Game, action: Action) -> Transition {
    let seat = game.actor().unwrap();
    game.step(seat, action)
        .unwrap_or_else(|err| panic!("seat {seat}, action {action:?}: {err}"))
}

#[test]
fn test_hosted_hands_settle_before_next_deal_and_keep_the_chip_ledger() {
    let settings = config();
    let (mut game, _) = fixture_with_config(
        &settings,
        &[5000, 5000],
        0,
        "As 2c Ah 3d 5h Kd 8s 9c 7h Jd Ts Qc",
    );
    game.wait_for_host = true;
    assert!(
        game.observation(0)
            .seats
            .iter()
            .all(|seat| seat.total_chips == 5000)
    );
    assert!(matches!(game.next_hand(), Err(GameError::IllegalAction)));
    act(&mut game, Action::AllIn);
    let settlement = act(&mut game, Action::Call);
    let first = game.observation(0);
    assert_eq!((first.hand_id, first.actor, first.pot), (1, None, 0));
    assert!(game.awaiting_next_hand());
    assert_eq!(
        (
            first.seats[0].stack,
            first.seats[0].rebuy_total,
            first.seats[0].total_chips
        ),
        (5000, 5000, 0)
    );
    assert_eq!(
        (
            first.seats[1].stack,
            first.seats[1].rebuy_total,
            first.seats[1].total_chips
        ),
        (10000, 0, 10000)
    );
    assert!(settlement.events.iter().any(|event| matches!(
        &event.kind, PublicEventKind::HandSettled(HandSettlement { results, .. }) if results[0].end_stack == 0
    )));
    assert!(matches!(game.timeout(), Err(GameError::Finished)));

    game.next_hand().unwrap();
    let opening = game.observation(0);
    assert_eq!(opening.hand_id, 2);
    assert_eq!(opening.seats[0].start_stack, 5000);
    assert_eq!(opening.seats[0].total_chips, 0);
    assert_eq!(opening.small_blind, first.big_blind);
    assert!(matches!(game.next_hand(), Err(GameError::IllegalAction)));

    // Control the showdown for both branches without changing the starting balances.
    for winner in 0..2 {
        let mut next = game.clone();
        for seat in &mut next.players {
            seat.stack = seat.start_stack;
        }
        let prefix = if winner == next.big_blind {
            "As 2c Ah 3d 5h Kd 8s 9c 7h Jd Ts Qc"
        } else {
            "2c As 3d Ah 5h Kd 8s 9c 7h Jd Ts Qc"
        };
        let mut deck: Vec<Card> = prefix
            .split_whitespace()
            .map(|card| card.parse().unwrap())
            .collect();
        let rest = ordered_deck()
            .into_iter()
            .filter(|card| !deck.contains(card))
            .collect::<Vec<_>>();
        deck.extend(rest);
        next.deck = deck;
        next.start_with_current_deck(&mut Transition::default())
            .unwrap();
        next.advance(next.big_blind, &mut Transition::default())
            .unwrap();

        if winner == 0 {
            act(&mut next, Action::RaiseTo { amount: 2000 });
            act(&mut next, Action::Call);
            while next.actor().is_some() {
                assert_eq!(next.observation(0).seats[0].total_chips, 0);
                act(&mut next, Action::Check);
            }
        } else {
            act(&mut next, Action::AllIn);
            act(&mut next, Action::Call);
        }
        let settled = next.observation(0);
        let seat = &settled.seats[0];
        assert_eq!((settled.hand_id, settled.actor, settled.pot), (2, None, 0));
        assert_eq!(
            (seat.stack, seat.rebuy_total, seat.total_chips),
            if winner == 0 {
                (7000, 5000, 2000)
            } else {
                (5000, 10000, -5000)
            }
        );
    }
}

#[test]
fn test_ledger_keeps_unsettled_bets_and_voided_hands_in_holdings() {
    let mut game = Game::new(&config(), 2, 7).unwrap();
    act(&mut game, Action::Call);
    let before = game.observation(0);
    assert!(before.seats.iter().all(|seat| seat.total_chips == 5000));
    game.void_hand("test redeal").unwrap();
    assert!(
        game.observation(0)
            .seats
            .iter()
            .all(|seat| seat.total_chips == 5000)
    );
}

#[test]
fn test_showdown_ranks_a_shared_board_and_excludes_a_folded_seat() {
    let (mut game, _) = fixture(
        &[10_000; 4],
        0,
        "2s 3s 4s 5s 6d 7d 8d 9d 2c Ah Kh Qh 3c Jh 4c Th",
    );
    game.wait_for_host = true;
    assert_eq!(game.actor(), Some(3));
    act(&mut game, Action::Fold);
    while let Some(seat) = game.actor() {
        let action = if game.to_call(seat) > 0 {
            Action::Call
        } else {
            Action::Check
        };
        act(&mut game, action);
    }

    let view = game.observation(0);
    let showdown = view.settlement.as_ref().unwrap().showdown.as_slice();
    let board = view.board;
    assert_eq!(
        showdown
            .iter()
            .map(|entry| (entry.seat, entry.place))
            .collect::<Vec<_>>(),
        [(0, 1), (1, 1), (2, 1)]
    );
    assert!(showdown.iter().all(|entry| {
        entry.best_hand.cards == board.as_slice()
            && entry.best_hand.rank.category == 8
            && entry.best_hand.rank.tiebreak[0] == 14
    }));
    assert!(view.seats[3].hole_cards.is_none());
    game.next_hand().unwrap();
    assert!(game.observation(0).settlement.is_none());
}

fn flop(stacks_after_preflop: &[Chips]) -> Game {
    let stacks: Vec<_> = stacks_after_preflop
        .iter()
        .map(|stack| stack + BIG_BLIND)
        .collect();
    let (mut game, _) = fixture(&stacks, stacks.len() - 1, "");
    while game.street == Street::Preflop {
        let action = if game.to_call(game.actor().unwrap()) == 0 {
            Action::Check
        } else {
            Action::Call
        };
        act(&mut game, action);
    }
    assert_eq!(game.street, Street::Flop);
    assert_eq!(game.actor(), Some(0));
    game
}

fn allowed(game: &Game, action: Action) -> bool {
    game.legal_actions(game.actor().unwrap())
        .iter()
        .any(|spec| spec.accepts(action))
}

fn minimum_raise(game: &Game) -> Option<Chips> {
    game.legal_actions(game.actor().unwrap())
        .iter()
        .find_map(|spec| match spec {
            ActionSpec::RaiseTo { min_to, .. } => Some(*min_to),
            _ => None,
        })
}

fn action_details(transition: &Transition) -> (Seat, Action, Chips, bool) {
    match transition.events[0].kind {
        PublicEventKind::ActionTaken {
            seat,
            action,
            paid,
            timed_out,
            ..
        } => (seat, action, paid, timed_out),
        ref other => panic!("missing action, found {other:?}"),
    }
}

fn results(transition: &Transition, hand: u64) -> &[SeatResult] {
    transition
        .events
        .iter()
        .find_map(|event| match &event.kind {
            PublicEventKind::HandSettled(HandSettlement { results, .. })
                if event.hand_id == hand =>
            {
                Some(results.as_slice())
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn test_s01_h08_a01_a20_heads_up_deal_burns_and_bb_option() {
    let (mut game, open) = fixture(&[10_000; 2], 0, "As Ad Kc Tc 2d 4h 6h 7c 8c Qc 2s Th");
    assert_eq!(
        (game.button, game.small_blind, game.big_blind, game.actor()),
        (0, 0, 1, Some(0))
    );
    assert_eq!(
        game.observation(0).seats[0].hole_cards,
        Some(["Ad".parse().unwrap(), "Tc".parse().unwrap()])
    );
    assert_eq!(game.observation(0).seats[1].hole_cards, None);
    assert_eq!(
        game.observation(1).seats[1].hole_cards,
        Some(["As".parse().unwrap(), "Kc".parse().unwrap()])
    );
    assert_eq!(open.events.len(), 1);
    assert_eq!(open.for_seat(0).len(), 2);
    act(&mut game, Action::Call);
    assert_eq!(game.actor(), Some(1));
    assert!(allowed(&game, Action::Check));
    assert_eq!(minimum_raise(&game), Some(200));
    let before = game.observation(1);
    for illegal in [Action::Fold, Action::Call] {
        assert_eq!(game.step(1, illegal).err(), Some(GameError::IllegalAction));
        assert_eq!(game.observation(1), before);
    }
    act(&mut game, Action::Check);
    assert_eq!(game.actor(), Some(1));
    for _ in 0..4 {
        act(&mut game, Action::Check);
    }
    assert_eq!(game.street, Street::River);
    assert_eq!(
        game.board.iter().map(Card::to_string).collect::<Vec<_>>(),
        ["4h", "6h", "7c", "Qc", "Th"]
    );
    assert_eq!(
        game.burns.iter().map(Card::to_string).collect::<Vec<_>>(),
        ["2d", "8c", "2s"]
    );
}

#[test]
fn test_h09_p06_p07_uncontested_fold_separates_refund_and_payout() {
    let (mut game, _) = fixture(&[10_000; 2], 0, "");
    let transition = act(&mut game, Action::Fold);
    let first_hand: Vec<_> = transition
        .events
        .iter()
        .filter(|e| e.hand_id == 1)
        .map(|e| &e.kind)
        .collect();
    assert!(matches!(first_hand.as_slice(), [
        PublicEventKind::ActionTaken { .. }, PublicEventKind::Refund { seat: 1, amount: 50 },
        PublicEventKind::HandSettled(HandSettlement { pots, .. })] if pots.len() == 1 && pots[0].amount == 100));
    assert_eq!(
        results(&transition, 1)
            .iter()
            .map(|p| p.end_stack)
            .collect::<Vec<_>>(),
        [9_950, 10_050]
    );
    assert_eq!(game.hand_id, 2);
    assert_eq!(game.button, 1);
    for viewer in [0, 1] {
        assert_eq!(transition.for_seat(viewer).iter().filter(|e| matches!(
            e.kind, PlayerEventKind::Private(PrivateEventKind::HoleCards { seat, .. }) if seat == viewer
        )).count(), 1);
    }
}

#[test]
fn test_a02_a03_a05_a07_target_deltas_and_failed_action_is_atomic() {
    let mut game = flop(&[9_900; 3]);
    act(&mut game, Action::BetTo { amount: 100 });
    act(&mut game, Action::RaiseTo { amount: 300 });
    act(&mut game, Action::Call);
    assert_eq!(game.actor(), Some(0));
    assert_eq!(minimum_raise(&game), Some(500));
    let before = game.observation(0);
    assert_eq!(
        game.step(0, Action::RaiseTo { amount: 450 }).err(),
        Some(GameError::IllegalAction)
    );
    assert_eq!(
        game.step(1, Action::Call).err(),
        Some(GameError::NotYourTurn)
    );
    assert_eq!(game.observation(0), before);
    let mut call = game.clone();
    assert_eq!(action_details(&act(&mut call, Action::Call)).2, 200);
    assert_eq!(
        action_details(&act(&mut game, Action::RaiseTo { amount: 700 })).2,
        600
    );
    assert_eq!((game.current_bet, game.last_full_raise), (700, 400));
}

#[test]
fn test_a04_a19_short_call_keeps_side_pot_hands_private() {
    let (mut game, _) = fixture(&[14_910, 14_910, 180], 0, "");
    act(&mut game, Action::RaiseTo { amount: 300 });
    act(&mut game, Action::Call);
    let transition = act(&mut game, Action::Call);
    assert_eq!(action_details(&transition).2, 80);
    assert_eq!(game.street, Street::Flop);
    assert_eq!(game.actor(), Some(1));
    let view = game.observation(0);
    assert!(view.seats[2].all_in);
    assert_eq!(view.seats[2].hole_cards, None);
    assert!(
        transition
            .events
            .iter()
            .all(|e| !matches!(e.kind, PublicEventKind::CardsRevealed { .. }))
    );
    assert!(allowed(&game, Action::BetTo { amount: 100 }));
}

#[test]
fn test_a06_incomplete_increase_preserves_previous_increment() {
    let mut game = flop(&[9_900, 9_900, 350, 19_450]);
    for action in [
        Action::BetTo { amount: 100 },
        Action::RaiseTo { amount: 300 },
        Action::AllIn,
    ] {
        act(&mut game, action);
    }
    assert_eq!(
        (game.current_bet, game.last_full_raise, minimum_raise(&game)),
        (350, 200, Some(550))
    );
}

#[test]
fn test_a08_a14_single_short_raise_does_not_reopen_or_allow_all_in_raise() {
    let mut game = flop(&[10_000, 260, 19_440]);
    for action in [Action::BetTo { amount: 200 }, Action::AllIn, Action::Call] {
        act(&mut game, action);
    }
    assert_eq!(
        game.legal_actions(0),
        [ActionSpec::Fold, ActionSpec::Call { amount: 60 }]
    );
    let mut short = flop(&[180, 150, 29_370]);
    for action in [Action::BetTo { amount: 100 }, Action::AllIn, Action::Call] {
        act(&mut short, action);
    }
    assert_eq!(
        short.legal_actions(0),
        [ActionSpec::Fold, ActionSpec::Call { amount: 50 }]
    );
    assert_eq!(
        short.step(0, Action::AllIn).err(),
        Some(GameError::IllegalAction)
    );
    act(&mut short, Action::Call);
    assert_eq!(short.players[0].stack, 30);
}

#[test]
fn test_a09_a10_a11_cumulative_reopening_is_specific_to_each_seat() {
    let mut game = flop(&[10_000, 260, 10_000, 400, 28_840]);
    for action in [
        Action::BetTo { amount: 200 },
        Action::AllIn,
        Action::Call,
        Action::AllIn,
        Action::Call,
    ] {
        act(&mut game, action);
    }
    assert_eq!(game.actor(), Some(0));
    assert_eq!(minimum_raise(&game), Some(600));
    let mut flat = game.clone();
    act(&mut flat, Action::Call);
    assert_eq!(flat.actor(), Some(2));
    assert_eq!(
        flat.legal_actions(2),
        [ActionSpec::Fold, ActionSpec::Call { amount: 140 }]
    );
    act(&mut game, Action::RaiseTo { amount: 600 });
    assert_eq!(game.actor(), Some(2));
    assert_eq!(minimum_raise(&game), Some(800));
}

#[test]
fn test_a12_a13_a23_postflop_short_open_and_first_full_raise() {
    let mut checked = flop(&[10_000, 60, 19_640]);
    for action in [Action::Check, Action::AllIn, Action::Call] {
        act(&mut checked, action);
    }
    assert_eq!(
        checked.legal_actions(0),
        [ActionSpec::Fold, ActionSpec::Call { amount: 60 }]
    );
    let mut game = flop(&[60, 10_000, 19_640]);
    act(&mut game, Action::AllIn);
    assert_eq!(minimum_raise(&game), Some(160));
    assert!(allowed(&game, Action::Call));
    assert!(!allowed(&game, Action::RaiseTo { amount: 100 }));
    act(&mut game, Action::RaiseTo { amount: 160 });
    assert_eq!(minimum_raise(&game), Some(260));
}

#[test]
fn test_a15_a16_a17_a18_a22_nominal_and_effective_short_blinds() {
    let (mut multi, _) = fixture(&[14_930, 15_000, 70], 0, "");
    assert_eq!(multi.to_call(0), 100);
    assert_eq!(multi.observation(0).current_bet, 100);
    assert_eq!(minimum_raise(&multi), Some(200));
    act(&mut multi, Action::Fold);
    assert_eq!(multi.observation(1).current_bet, 70);
    assert_eq!(
        multi.legal_actions(1),
        [ActionSpec::Fold, ActionSpec::Call { amount: 20 }]
    );
    let (heads_up, _) = fixture(&[19_930, 70], 0, "");
    assert_eq!(heads_up.observation(0).current_bet, 70);
    assert_eq!(
        heads_up.legal_actions(0),
        [ActionSpec::Fold, ActionSpec::Call { amount: 20 }]
    );
    let (mut no_overcall, _) = fixture(&[29_780, 150, 70], 0, "");
    act(&mut no_overcall, Action::Fold);
    assert_eq!(no_overcall.players[1].stack, 100);
    assert_eq!(
        no_overcall.step(1, Action::AllIn).err(),
        Some(GameError::IllegalAction)
    );
    let t = act(&mut no_overcall, Action::Call);
    assert_eq!(action_details(&t).2, 20);
    assert!(
        t.events
            .iter()
            .any(|e| e.hand_id == 1 && matches!(e.kind, PublicEventKind::CardsRevealed { .. }))
    );
    let (_, open) = fixture(&[19_970, 30], 0, "");
    let events: Vec<_> = open
        .events
        .iter()
        .filter(|e| e.hand_id == 1)
        .map(|e| &e.kind)
        .collect();
    assert!(
        matches!(events.as_slice(), [PublicEventKind::HandStarted { .. },
        PublicEventKind::Refund { seat: 0, amount: 20 }, PublicEventKind::CardsRevealed { .. },
        PublicEventKind::BoardDealt { .. }, PublicEventKind::BoardDealt { .. }, PublicEventKind::BoardDealt { .. },
        PublicEventKind::HandSettled(HandSettlement { pots, .. })] if pots[0].amount == 60)
    );
}

#[test]
fn test_a21_a_bettor_needs_no_second_action_after_the_last_call() {
    let mut game = flop(&[9_900; 3]);
    for action in [Action::BetTo { amount: 100 }, Action::Call, Action::Call] {
        act(&mut game, action);
    }
    assert_eq!(game.street, Street::Turn);
    assert_eq!(game.actor(), Some(0));
    assert_eq!(game.observation(0).pot, 600);
}

#[test]
fn test_s02_multiway_hand_keeps_positions_after_folds_to_two() {
    let (mut game, _) = fixture(&[10_000; 4], 0, "");
    for action in [Action::Fold, Action::Fold, Action::Call, Action::Check] {
        act(&mut game, action);
    }
    assert_eq!(
        (game.button, game.small_blind, game.big_blind, game.actor()),
        (0, 1, 2, Some(1))
    );
    assert_eq!(game.street, Street::Flop);
}

#[test]
fn test_s03_s04_s05_s06_heads_up_transition_and_dead_small_blind_marker() {
    for (busted, btn, bb) in [(0, 2, 1), (1, 2, 0), (2, 1, 0)] {
        let (mut game, _) = fixture(&[10_000; 3], 0, "");
        game.players[busted].stack = 0;
        game.move_positions().unwrap();
        assert_eq!(
            (game.button, game.small_blind, game.big_blind),
            (btn, btn, bb)
        );
    }
    let (mut game, _) = fixture(&[10_000; 5], 0, "");
    game.players[2].stack = 0;
    game.move_positions().unwrap();
    assert_eq!((game.button, game.small_blind, game.big_blind), (1, 2, 3));
    game.deal_hand(&mut Transition::default()).unwrap();
    assert_eq!(game.players[2].street_paid, 0);
    assert_eq!(game.players[2].cards, None);
    assert_eq!(game.players[3].cards.unwrap()[0], game.deck[0]);
    game.move_positions().unwrap();
    assert_eq!((game.button, game.small_blind, game.big_blind), (2, 3, 4));
}

#[test]
fn test_o01_o02_o03_timeouts_and_all_in_eligibility() {
    let mut game = flop(&[9_900; 3]);
    assert_eq!(
        action_details(&game.timeout().unwrap()),
        (0, Action::Check, 0, true)
    );
    act(&mut game, Action::AllIn);
    assert_eq!(game.actor(), Some(2));
    assert_eq!(
        action_details(&game.timeout().unwrap()),
        (2, Action::Fold, 0, true)
    );
    let end = act(&mut game, Action::AllIn);
    let contested = end
        .events
        .iter()
        .find_map(|e| match &e.kind {
            PublicEventKind::HandSettled(HandSettlement { pots, .. }) => Some(pots),
            _ => None,
        })
        .unwrap();
    assert_eq!(contested[0].eligible, [0, 1]);
}

#[test]
fn test_o06_o07_checkpoint_and_void_hand() {
    let (mut game, _) = fixture(&[10_000; 3], 0, "");
    for action in [Action::RaiseTo { amount: 350 }, Action::Call] {
        act(&mut game, action);
    }
    let checkpoint = game.clone();
    let original = act(&mut game, Action::Call);
    let mut restored = checkpoint.clone();
    let replay = act(&mut restored, Action::Call);
    for seat in 0..3 {
        assert_eq!(original.for_seat(seat), replay.for_seat(seat));
        assert_eq!(game.observation(seat), restored.observation(seat));
    }
    let old_deck = restored.deck.clone();
    let ret = restored.void_hand("test fault").unwrap();
    assert_eq!((restored.hand_id, restored.attempt_id), (1, 2));
    assert_eq!(
        (restored.button, restored.small_blind, restored.big_blind),
        (0, 1, 2)
    );
    assert_eq!(restored.observation(0).pot, 150);
    assert_eq!(
        restored
            .players
            .iter()
            .map(|p| p.start_stack)
            .collect::<Vec<_>>(),
        [10_000; 3]
    );
    assert_ne!(restored.deck, old_deck);
    assert!(
        matches!(&ret.events[0].kind, PublicEventKind::HandVoided { reason, restored_stacks }
        if reason == "test fault" && restored_stacks == &[10_000; 3])
    );
    assert_eq!(ret.events[0].attempt_id, 1);
    assert_eq!(ret.events[1].attempt_id, 2);
}

#[test]
fn test_corrupt_hidden_card_or_table_total_cannot_be_confirmed() {
    let game = Game::new(&config(), 4, 12).unwrap();
    let mut bad_deck = game.clone();
    bad_deck.deck[51] = bad_deck.deck[50];
    assert_eq!(bad_deck.validate(), Err(GameError::InvalidState));
    let actor = bad_deck.actor().unwrap();
    assert_eq!(
        bad_deck.step(actor, Action::Call).err(),
        Some(GameError::InvalidState)
    );
    assert_eq!(bad_deck.observation(actor), game.observation(actor));

    let mut heads_up = Game::new(&config(), 2, 12).unwrap();
    heads_up.deck[51] = heads_up.deck[50];
    let actor = heads_up.actor().unwrap();
    assert_eq!(
        heads_up.step(actor, Action::Fold).err(),
        Some(GameError::InvalidState)
    );
    assert_eq!(heads_up.observation(actor).hand_id, 1);
    let redeal = heads_up.void_hand("invalid deck").unwrap();
    assert!(matches!(
        redeal.events[0].kind,
        PublicEventKind::HandVoided { .. }
    ));
    assert_eq!(heads_up.observation(actor).attempt_id, 2);
    heads_up.validate().unwrap();

    let mut missing_chips = game.clone();
    missing_chips.players[0].start_stack -= 1;
    missing_chips.players[0].stack -= 1;
    assert_eq!(missing_chips.validate(), Err(GameError::InvalidState));
}

#[test]
fn test_o08_chapter_13_hand_and_all_player_histories() {
    let (mut game, _) = fixture_with_config(
        &config(),
        &[5_000; 3],
        0,
        "8d Kh As 6c Qs Kd 3h Kc 7d 2s 4h 9h 5h Jc",
    );
    let actions = [
        Action::RaiseTo { amount: 60 },
        Action::Call,
        Action::Call,
        Action::Check,
        Action::BetTo { amount: 80 },
        Action::Call,
        Action::Fold,
        Action::Check,
        Action::BetTo { amount: 160 },
        Action::Call,
        Action::Check,
        Action::Check,
    ];
    let mut transitions = Vec::new();
    for action in actions {
        transitions.push(act(&mut game, action));
    }
    let last = transitions.last().unwrap();
    let final_seats = results(last, 1);
    assert_eq!(
        final_seats.iter().map(|p| p.end_stack).collect::<Vec<_>>(),
        [5_360, 4_940, 4_700]
    );
    assert_eq!(
        final_seats.iter().map(|p| p.net_change).collect::<Vec<_>>(),
        [360, -60, -300]
    );
    let shown = last
        .events
        .iter()
        .find_map(|e| match &e.kind {
            PublicEventKind::CardsRevealed { players } => Some(players),
            _ => None,
        })
        .unwrap();
    assert_eq!(shown.iter().map(|p| p.seat).collect::<Vec<_>>(), [0, 2]);
    assert_eq!(
        (game.hand_id, game.button, game.small_blind, game.big_blind),
        (2, 1, 2, 0)
    );
}

#[test]
fn test_simultaneous_eliminations_use_preblind_stacks_and_competition_rank() {
    for (stacks, expected) in [
        ([15_000, 7_500, 7_500], [1, 2, 2]),
        ([15_000, 6_000, 9_000], [1, 3, 2]),
    ] {
        let (mut game, _) = fixture(&stacks, 0, "Kd Kc As Qd Qc Ad 3h 2h 3s 7d 4h 9h 5h Jc");
        for _ in 0..3 {
            act(&mut game, Action::AllIn);
        }
        assert_eq!(game.champion, Some(0));
        assert_eq!(game.actor(), None);
        assert_eq!(
            game.players
                .iter()
                .map(|p| p.rank.unwrap())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(game.players[0].stack, 30_000);
        assert_eq!(game.observation(0).pot, 0);
        assert_eq!(game.step(0, Action::Check).err(), Some(GameError::Finished));
    }
}

#[test]
fn test_fixed_player_count_bounds_and_action_encoding() {
    assert!(matches!(
        Game::new(&config(), 1, 0),
        Err(GameError::InvalidPlayerCount)
    ));
    assert!(matches!(
        Game::new(&config(), 9, 0),
        Err(GameError::InvalidPlayerCount)
    ));
    use serde::de::value::{Error, MapDeserializer};
    for (tag, action) in [
        ("FOLD", Action::Fold),
        ("CHECK", Action::Check),
        ("CALL", Action::Call),
        ("ALL_IN", Action::AllIn),
    ] {
        assert_eq!(
            Action::deserialize(MapDeserializer::<_, Error>::new(
                [("type", tag)].into_iter()
            )),
            Ok(action)
        );
        let extra = [("type", tag), ("amount", "100")];
        assert!(Action::deserialize(MapDeserializer::<_, Error>::new(extra.into_iter())).is_err());
    }
}
