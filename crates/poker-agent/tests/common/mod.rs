use poker_core::{ActionSpec, Game, GameConfig, PlayerView, Street};
pub fn config() -> GameConfig {
    GameConfig::from_json(include_str!("../../../../config/game.json")).unwrap()
}
pub fn view(hole: &str, board: &str) -> PlayerView {
    let mut v = Game::new(&config(), 2, 1).unwrap().observation(0);
    v.actor = Some(0);
    v.button = 0;
    v.small_blind = 0;
    v.big_blind = 1;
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
    for s in &mut v.seats {
        s.stack = 4000;
        s.street_paid = 0;
        s.hand_paid = 100;
        s.folded = false;
        s.all_in = false;
        s.hole_cards = None;
    }
    v.seats[0].hole_cards = Some(
        hole.split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect::<Vec<_>>()
            .try_into()
            .unwrap(),
    );
    v.pot = 200;
    v.current_bet = 0;
    v.legal_actions = vec![
        ActionSpec::Check,
        ActionSpec::BetTo {
            min_to: 20,
            max_to: 4000,
        },
        ActionSpec::AllIn { amount: 4000 },
    ];
    v
}
