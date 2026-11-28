use super::*;
#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
#[test]
fn test_public_board_tie_and_side_pot() {
    let mut v = view("2s 3s", "Ah Kh Qh Jh Th");
    let e = estimate(&v, &v.seats[0], 0, 64, &mut StdRng::seed_from_u64(1));
    assert_eq!(e.equity, 0.5);
    assert_eq!(e.return_chips, 100.0);
    v.seats.push(v.seats[1].clone());
    v.seats[2].seat = 2;
    v.seats[0].stack = 100;
    v.seats[0].hand_paid = 100;
    v.seats[1].hand_paid = 1000;
    v.seats[2].hand_paid = 1000;
    for s in &mut v.seats[1..] {
        s.all_in = true;
        s.stack = 0;
    }
    let e = estimate(&v, &v.seats[0], 100, 64, &mut StdRng::seed_from_u64(1));
    assert_eq!(e.contestable, 600);
    assert!((e.return_chips - 200.0).abs() < 0.001);
}
#[test]
fn test_known_opponent_win_loss_and_folded_money() {
    let mut v = view("As Ad", "Ah 8c 2d 4s 9h");
    v.seats[1].hole_cards = Some(["Ks".parse().unwrap(), "Kd".parse().unwrap()]);
    let e = estimate(&v, &v.seats[0], 0, 32, &mut StdRng::seed_from_u64(1));
    assert_eq!(e.equity, 1.0);
    assert_eq!(e.return_chips, 200.0);
    v.seats[1].hole_cards = Some(["3s".parse().unwrap(), "5d".parse().unwrap()]);
    let e = estimate(&v, &v.seats[0], 0, 32, &mut StdRng::seed_from_u64(1));
    assert_eq!(e.equity, 0.0);
    let mut folded = v.seats[1].clone();
    folded.seat = 2;
    folded.folded = true;
    folded.hole_cards = None;
    v.seats.push(folded);
    assert_eq!(layers(&v, &v.seats[0], 0)[0].amount, 300);
    assert_eq!(layers(&v, &v.seats[0], 0)[0].contenders, vec![0, 1]);
}
