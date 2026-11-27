use std::fmt;

use serde::{Deserialize, Serialize};

use crate::hand_eval::HandRank;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Payout {
    pub seat: usize,
    /// Total chips credited to this seat, including its odd chip when applicable.
    pub amount: u32,
    pub odd_chip: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Pot {
    pub amount: u32,
    pub eligible: Vec<usize>,
    /// Winners and payouts start at the first winning seat clockwise after the button.
    pub winners: Vec<usize>,
    pub payouts: Vec<Payout>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SettlementError {
    InvalidSeatLayout,
    UncalledChips,
    NoEligiblePlayer,
    MissingRank(usize),
    AmountOverflow,
}

impl fmt::Display for SettlementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSeatLayout => f.write_str("invalid seat layout for settlement"),
            Self::UncalledChips => {
                f.write_str("uncalled contributions must be refunded before settlement")
            }
            Self::NoEligiblePlayer => f.write_str("a pot has no eligible player"),
            Self::MissingRank(seat) => write!(f, "missing showdown rank for seat {seat}"),
            Self::AmountOverflow => f.write_str("total contributions exceed the chip amount range"),
        }
    }
}

impl std::error::Error for SettlementError {}

/// The unique bettor and their excess above the second-highest payment, including folded seats.
/// Call only after the street has no pending responses.
pub fn uncalled_refund(street_paid: &[u32]) -> Option<(usize, u32)> {
    let (seat, &highest) = street_paid
        .iter()
        .enumerate()
        .max_by_key(|&(_, paid)| paid)?;
    let second = street_paid
        .iter()
        .enumerate()
        .filter(|&(other, _)| other != seat)
        .map(|(_, &paid)| paid)
        .max()
        .unwrap_or(0);
    (highest > second).then_some((seat, highest - second))
}

/// Settle the net hand contributions after every street refund has been credited.
/// Slots retain their physical seat indexes, including eliminated and folded players.
/// Only pots contested by multiple eligible players require showdown ranks.
pub fn settle(
    hand_paid: &[u32],
    folded: &[bool],
    ranks: &[Option<HandRank>],
    button: usize,
) -> Result<Vec<Pot>, SettlementError> {
    let seats = hand_paid.len();
    if !(2..=9).contains(&seats) || seats != folded.len() || seats != ranks.len() || button >= seats
    {
        return Err(SettlementError::InvalidSeatLayout);
    }
    if uncalled_refund(hand_paid).is_some() {
        return Err(SettlementError::UncalledChips);
    }
    hand_paid
        .iter()
        .try_fold(0_u32, |sum, &paid| sum.checked_add(paid))
        .ok_or(SettlementError::AmountOverflow)?;

    let mut levels: Vec<u32> = hand_paid.iter().copied().filter(|&paid| paid > 0).collect();
    levels.sort_unstable();
    levels.dedup();
    let mut previous = 0;
    let mut layers: Vec<(u32, Vec<usize>)> = Vec::new();
    for level in levels {
        let contributors = hand_paid
            .iter()
            .enumerate()
            .filter(|&(_, &paid)| paid >= level);
        let amount = (level - previous) * contributors.clone().count() as u32;
        let eligible: Vec<_> = contributors
            .filter(|&(seat, _)| !folded[seat])
            .map(|(seat, _)| seat)
            .collect();
        if eligible.is_empty() {
            return Err(SettlementError::NoEligiblePlayer);
        }
        match layers.last_mut() {
            Some((total, previous_eligible)) if *previous_eligible == eligible => *total += amount,
            _ => layers.push((amount, eligible)),
        }
        previous = level;
    }

    let mut pots = Vec::with_capacity(layers.len());
    for (amount, eligible) in layers {
        let mut winners = eligible.clone();
        if eligible.len() > 1 {
            let mut best = None;
            for &seat in &eligible {
                let rank = ranks[seat].ok_or(SettlementError::MissingRank(seat))?;
                best = best.max(Some(rank));
            }
            winners.retain(|&seat| ranks[seat] == best);
        }
        winners.sort_unstable_by_key(|&seat| (seat + seats - (button + 1) % seats) % seats);
        let winner_count = winners.len() as u32;
        let share = amount / winner_count;
        let remainder = amount % winner_count;
        let payouts = winners
            .iter()
            .enumerate()
            .map(|(index, &seat)| {
                let odd_chip = (index as u32) < remainder;
                Payout {
                    seat,
                    amount: share + u32::from(odd_chip),
                    odd_chip,
                }
            })
            .collect();
        pots.push(Pot {
            amount,
            eligible,
            winners,
            payouts,
        });
    }
    Ok(pots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hand_eval::evaluate;

    fn rank(cards: &str) -> Option<HandRank> {
        let cards: Vec<_> = cards
            .split_whitespace()
            .map(|card| card.parse().unwrap())
            .collect();
        Some(evaluate(&cards).unwrap())
    }

    #[test]
    fn test_p01_p02_p05_p07_two_side_pots_folded_money_and_one_refund() {
        let mut contributions = [500, 1200, 2000, 3000, 300];
        let ranks = [
            rank("2s 3s 4s 5s 6s"),
            rank("As Ah Ac Ad 2c"),
            rank("Ks Kh Kc 2h 2d"),
            rank("Ah Kh 9h 7h 2h"),
            None,
        ];
        let folded = [false, false, false, false, true];
        let (seat, refund) = uncalled_refund(&contributions).unwrap();
        assert_eq!((seat, refund), (3, 1000));
        contributions[seat] -= refund;
        assert_eq!(uncalled_refund(&contributions), None);
        let pots = settle(&contributions, &folded, &ranks, 4).unwrap();
        assert_eq!(pots.len(), 3);
        assert_eq!(
            (pots[0].amount, &pots[0].eligible, &pots[0].winners),
            (2300, &vec![0, 1, 2, 3], &vec![0])
        );
        assert_eq!(
            (pots[1].amount, &pots[1].eligible, &pots[1].winners),
            (2100, &vec![1, 2, 3], &vec![1])
        );
        assert_eq!(
            (pots[2].amount, &pots[2].eligible, &pots[2].winners),
            (1600, &vec![2, 3], &vec![2])
        );
        let credited: u32 = pots
            .iter()
            .flat_map(|pot| &pot.payouts)
            .map(|payout| payout.amount)
            .sum();
        assert_eq!(credited + refund, 7000);
    }

    #[test]
    fn test_p03_split_odd_chip_starts_after_physical_button() {
        let tied = rank("As Kd Qh Jc Ts");
        let pot = |button| {
            settle(
                &[50, 50, 1],
                &[false, false, true],
                &[tied, tied, None],
                button,
            )
            .unwrap()
            .remove(0)
        };
        assert_eq!(
            pot(0).payouts,
            [
                Payout {
                    seat: 1,
                    amount: 51,
                    odd_chip: true
                },
                Payout {
                    seat: 0,
                    amount: 50,
                    odd_chip: false
                },
            ]
        );
        assert_eq!(
            pot(2).payouts[0],
            Payout {
                seat: 0,
                amount: 51,
                odd_chip: true
            }
        );
    }

    #[test]
    fn test_p04_merge_equal_eligible_layers_before_splitting() {
        let tied = rank("As Kd Qh Jc Ts");
        let pots = settle(
            &[605, 605, 201, 302, 403, 504],
            &[false, false, true, true, true, true],
            &[tied, tied, None, None, None, None],
            5,
        )
        .unwrap();
        assert_eq!(pots.len(), 1);
        assert_eq!(pots[0].amount, 2620);
        assert_eq!(
            pots[0].payouts,
            [
                Payout {
                    seat: 0,
                    amount: 1310,
                    odd_chip: false
                },
                Payout {
                    seat: 1,
                    amount: 1310,
                    odd_chip: false
                },
            ]
        );
    }

    #[test]
    fn test_p06_fold_award_requires_no_showdown_and_excludes_uncalled_chips() {
        let mut paid = [50, 300, 100];
        let folded = [true, false, true];
        assert_eq!(
            settle(&paid, &folded, &[None; 3], 0),
            Err(SettlementError::UncalledChips)
        );
        let (seat, refund) = uncalled_refund(&paid).unwrap();
        assert_eq!((seat, refund), (1, 200));
        paid[seat] -= refund;
        let pots = settle(&paid, &folded, &[None; 3], 0).unwrap();
        assert_eq!(pots.len(), 1);
        assert_eq!(
            pots[0].payouts,
            [Payout {
                seat,
                amount: 250,
                odd_chip: false
            }]
        );
        assert_eq!(uncalled_refund(&[0, 0, 100]), Some((2, 100)));
        assert!(
            settle(&[0, 0, 0], &folded, &[None; 3], 0)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn test_invalid_pot_never_awards_chips() {
        assert_eq!(
            settle(&[50, 50], &[true, true], &[None; 2], 0),
            Err(SettlementError::NoEligiblePlayer)
        );
        assert_eq!(
            settle(&[50, 50], &[false, false], &[None; 2], 0),
            Err(SettlementError::MissingRank(0))
        );
        assert_eq!(
            settle(&[50, 50], &[false], &[None; 2], 0),
            Err(SettlementError::InvalidSeatLayout)
        );
        assert_eq!(
            settle(&[u32::MAX; 2], &[false, false], &[None; 2], 0),
            Err(SettlementError::AmountOverflow)
        );
    }
}
