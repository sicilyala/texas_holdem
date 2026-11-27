use serde::{Deserialize, Serialize};
use std::cmp::Reverse;

use crate::cards::{Card, CardError};

/// The category (0 = high card, 8 = straight flush) and the ordered ranks from rule §4.4.
/// Unused tiebreak positions are zero. Suits never break a tie.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct HandRank {
    pub category: u8,
    pub tiebreak: [u8; 5],
}

fn rank_five(cards: [Card; 5]) -> HandRank {
    let flush = cards.iter().all(|card| card.suit() == cards[0].suit());
    let mut ranks = cards.map(Card::rank);
    ranks.sort_unstable_by(|a, b| b.cmp(a));

    // Group equal ranks, then put the most frequent groups first, with higher ranks first on ties.
    let mut groups = [(0_u8, 0_u8); 5];
    let mut distinct = 0;
    for rank in ranks {
        if distinct > 0 && groups[distinct - 1].1 == rank {
            groups[distinct - 1].0 += 1;
        } else {
            groups[distinct] = (1, rank);
            distinct += 1;
        }
    }
    groups.sort_unstable_by(|a, b| b.cmp(a));
    let straight_high = if ranks == [14, 5, 4, 3, 2] {
        Some(5)
    } else if distinct == 5 && ranks[0] - ranks[4] == 4 {
        Some(ranks[0])
    } else {
        None
    };

    let grouped_ranks = groups.map(|(_, rank)| rank);
    let (category, tiebreak) = match (flush, straight_high, groups[0].0, groups[1].0) {
        (true, Some(high), _, _) => (8, [high, 0, 0, 0, 0]),
        (_, _, 4, _) => (7, grouped_ranks),
        (_, _, 3, 2) => (6, grouped_ranks),
        (true, _, _, _) => (5, ranks),
        (_, Some(high), _, _) => (4, [high, 0, 0, 0, 0]),
        (_, _, 3, _) => (3, grouped_ranks),
        (_, _, 2, 2) => (2, grouped_ranks),
        (_, _, 2, _) => (1, grouped_ranks),
        _ => (0, ranks),
    };
    HandRank { category, tiebreak }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BestHand {
    pub rank: HandRank,
    pub cards: [Card; 5],
}

pub fn evaluate(cards: &[Card]) -> Result<HandRank, CardError> {
    Ok(evaluate_best(cards)?.rank)
}

/// Return the strongest combination of five cards. Equal combinations keep the first selection.
pub fn evaluate_best(cards: &[Card]) -> Result<BestHand, CardError> {
    if !(5..=7).contains(&cards.len()) {
        return Err(CardError::WrongCardCount(cards.len()));
    }
    for (index, &card) in cards.iter().enumerate() {
        if cards[..index].contains(&card) {
            return Err(CardError::Duplicate(card));
        }
    }

    let mut indices = [0, 1, 2, 3, 4];
    let first = indices.map(|i| cards[i]);
    let mut best = BestHand {
        rank: rank_five(first),
        cards: first,
    };
    // Advance the rightmost index that can grow, then fill in the following indexes in order.
    while let Some(index) = (0..5).rfind(|&i| indices[i] < cards.len() - 5 + i) {
        indices[index] += 1;
        for i in index + 1..5 {
            indices[i] = indices[i - 1] + 1;
        }
        let selected = indices.map(|i| cards[i]);
        let rank = rank_five(selected);
        if rank > best.rank {
            best = BestHand {
                rank,
                cards: selected,
            };
        }
    }
    // Order groups and kickers as in the comparison key. A wheel displays its ace last.
    if matches!(best.rank.category, 4 | 8) {
        let wheel = best.rank.tiebreak[0] == 5;
        best.cards.sort_by_key(|card| {
            let rank = card.rank();
            Reverse(if wheel && rank == 14 { 1 } else { rank })
        });
    } else {
        let ranks = best.rank.tiebreak;
        best.cards
            .sort_by_key(|card| ranks.iter().position(|&rank| rank == card.rank()));
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rank(text: &str) -> HandRank {
        let cards: Vec<_> = text
            .split_whitespace()
            .map(|card| card.parse().unwrap())
            .collect();
        evaluate(&cards).unwrap()
    }

    #[test]
    fn test_h02_h07_h10_uses_only_the_best_five_cards() {
        assert_eq!(rank("As Kd Qc Jh Ts 2c 3c"), rank("As Kd Qc Jh Ts 4d 5d"));
        assert_eq!(rank("As Ad 9c 9h 2s Kd Qc"), rank("As Ad 9c 9h 2s Kc Jd"));
        assert_eq!(rank("Ah 8h 6h 4h 2h"), rank("Ac 8c 6c 4c 2c"));
    }

    #[test]
    fn test_h03_h04_wheel_and_straight_boundaries() {
        let wheel = rank("2s 3d 4c 5h Ks Ad 9c");
        assert_eq!(
            wheel,
            HandRank {
                category: 4,
                tiebreak: [5, 0, 0, 0, 0]
            }
        );
        assert!(rank("2s 3d 4c 5h Ks 6d 8c") > wheel);
        assert_eq!(rank("Qc Kd Ah 2s 3c").category, 0);
        assert_eq!(rank("Kc Ad 2h 3s 4c").category, 0);
        assert_eq!(rank("Ah 2h 3h 4h 5h").tiebreak, [5, 0, 0, 0, 0]);
        assert_eq!(
            rank("Ah Kh Qh Jh Th 2s 2c"),
            HandRank {
                category: 8,
                tiebreak: [14, 0, 0, 0, 0]
            }
        );
    }

    #[test]
    fn test_best_five_cards_include_the_kickers_and_display_a_wheel_in_order() {
        let best = |text: &str| {
            let cards: Vec<Card> = text
                .split_whitespace()
                .map(|card| card.parse().unwrap())
                .collect();
            evaluate_best(&cards)
                .unwrap()
                .cards
                .map(|card| card.to_string())
                .join(" ")
        };
        assert_eq!(best("Ad Ks 2d Ah Tc Kh Jc"), "Ad Ah Ks Kh Jc");
        assert_eq!(best("As 5d 3h 2c Kc 4d Jc"), "5d 4d 3h 2c As");
    }

    #[test]
    fn test_h05_h06_full_house_and_flush_order() {
        assert!(rank("8s 8h 8d 2c 2d") > rank("7s 7h 7d Ac Ad"));
        assert!(rank("As Js 9s 6s 2s") > rank("Ah Jh 8h 7h 3h"));
        assert_eq!(rank("7s 7h 7d 8c 8d 8h As").tiebreak, [8, 7, 0, 0, 0]);
        assert_eq!(rank("As Ad Qs Qc Jh Js 2c").tiebreak, [14, 12, 11, 0, 0]);
    }

    #[test]
    fn test_all_nine_category_numbers_and_tiebreak_positions() {
        let hands = [
            ("Ad Js 9h 7c 2s", [14, 11, 9, 7, 2]),
            ("Qs Qh Ad 7s 3c", [12, 14, 7, 3, 0]),
            ("Qs Qh 7d 7s Ac", [12, 7, 14, 0, 0]),
            ("7s 7h 7d As Kc", [7, 14, 13, 0, 0]),
            ("6s 7h 8c 9d Ts", [10, 0, 0, 0, 0]),
            ("As Js 9s 7s 2s", [14, 11, 9, 7, 2]),
            ("Js Jh Jd 7s 7c", [11, 7, 0, 0, 0]),
            ("8s 8h 8d 8c As", [8, 14, 0, 0, 0]),
            ("6s 7s 8s 9s Ts", [10, 0, 0, 0, 0]),
        ];
        for (category, (cards, tiebreak)) in hands.iter().enumerate() {
            assert_eq!(
                rank(cards),
                HandRank {
                    category: category as u8,
                    tiebreak: *tiebreak
                }
            );
        }
    }

    #[test]
    fn test_rejects_duplicate_cards_and_invalid_hand_sizes() {
        let ace: Card = "As".parse().unwrap();
        assert_eq!(evaluate(&[ace; 5]), Err(CardError::Duplicate(ace)));
        for count in [0, 4, 8] {
            assert_eq!(
                evaluate(&vec![ace; count]),
                Err(CardError::WrongCardCount(count))
            );
        }
    }
}
