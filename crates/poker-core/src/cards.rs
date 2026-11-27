use std::fmt;
use std::str::FromStr;

use rand::{Rng, seq::SliceRandom};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

const RANKS: &[u8; 13] = b"23456789TJQKA";
const SUITS: &[u8; 4] = b"shdc";

/// A card from a standard 52-card deck. Its text and JSON forms are e.g. `As` or `Th`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Card(u8);

impl Card {
    pub fn rank(self) -> u8 {
        self.0 % 13 + 2
    }

    pub fn suit(self) -> char {
        char::from(SUITS[usize::from(self.0 / 13)])
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CardError {
    InvalidCard,
    WrongCardCount(usize),
    Duplicate(Card),
}

impl fmt::Display for CardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCard => {
                f.write_str("expected a rank (2–9, T, J, Q, K, A) and a suit (s, h, d, c)")
            }
            Self::WrongCardCount(count) => write!(f, "expected 5 to 7 cards, received {count}"),
            Self::Duplicate(card) => write!(f, "duplicate card {card}"),
        }
    }
}

impl std::error::Error for CardError {}

impl fmt::Display for Card {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rank = char::from(RANKS[usize::from(self.0 % 13)]);
        write!(f, "{rank}{}", self.suit())
    }
}

impl FromStr for Card {
    type Err = CardError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let [rank, suit] = text.as_bytes() else {
            return Err(CardError::InvalidCard);
        };
        let rank = RANKS
            .iter()
            .position(|value| value == rank)
            .ok_or(CardError::InvalidCard)?;
        let suit = SUITS
            .iter()
            .position(|value| value == suit)
            .ok_or(CardError::InvalidCard)?;
        Ok(Self((suit * 13 + rank) as u8))
    }
}

impl Serialize for Card {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Card {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(de::Error::custom)
    }
}

pub fn ordered_deck() -> Vec<Card> {
    (0..52).map(Card).collect()
}

/// Index zero is the top of the deck. Deal sequentially from this order.
pub fn shuffled_deck<R: Rng + ?Sized>(rng: &mut R) -> Vec<Card> {
    let mut deck = ordered_deck();
    deck.shuffle(rng);
    deck
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{SeedableRng, rngs::StdRng};
    use std::collections::HashSet;

    #[test]
    fn test_h01_standard_deck_and_card_encoding() {
        let deck = ordered_deck();
        assert_eq!(deck.len(), 52);
        assert_eq!(deck.iter().copied().collect::<HashSet<_>>().len(), 52);
        for card in deck {
            assert_eq!(card.to_string().parse(), Ok(card));
        }
        assert_eq!("As".parse::<Card>().unwrap().rank(), 14);
        assert_eq!("Th".parse::<Card>().unwrap().suit(), 'h');
        for invalid in ["10h", "aS", "AS", "1s", "2x", "🃏", ""] {
            assert_eq!(invalid.parse::<Card>(), Err(CardError::InvalidCard));
        }
    }

    #[test]
    fn test_seeded_shuffle_is_reproducible_and_keeps_all_cards() {
        let first = shuffled_deck(&mut StdRng::seed_from_u64(42));
        let replay = shuffled_deck(&mut StdRng::seed_from_u64(42));
        assert_eq!(first, replay);
        assert_ne!(first, ordered_deck());
        assert_eq!(
            first.into_iter().collect::<HashSet<_>>(),
            ordered_deck().into_iter().collect()
        );
    }
}
