//! Shared game settings. Callers own file access; the engine owns validation.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameConfig {
    pub ruleset_id: String,
    pub min_player_count: u8,
    pub max_player_count: u8,
    pub default_player_count: u8,
    pub chip_unit: u32,
    pub small_blind: u32,
    pub big_blind: u32,
    pub initial_chips: u32,
    pub action_timeout_seconds: u64,
}

impl GameConfig {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let config: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        config.validate()?;
        Ok(config)
    }

    pub fn player_counts(&self) -> std::ops::RangeInclusive<u8> {
        self.min_player_count..=self.max_player_count
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.ruleset_id != crate::RULESET_ID {
            return Err("ruleset_id must match the engine ruleset".into());
        }
        if self.min_player_count < 2
            || !self.player_counts().contains(&self.default_player_count)
            || u16::from(self.max_player_count) * 2 + 8 > 52
        {
            return Err("invalid player count range or deck capacity".into());
        }
        if self.chip_unit != 1
            || self.small_blind == 0
            || self.small_blind >= self.big_blind
            || self.initial_chips < self.big_blind
            || self
                .initial_chips
                .checked_mul(u32::from(self.max_player_count))
                .is_none()
        {
            return Err("invalid chip unit, blinds, or initial chips".into());
        }
        if self.action_timeout_seconds == 0 || self.action_timeout_seconds > u64::MAX / 1000 {
            return Err("action_timeout_seconds must be positive and fit milliseconds".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const JSON: &str = include_str!("../../../config/game.json");

    #[test]
    fn test_defaults_and_runtime_overrides() {
        let config = GameConfig::from_json(JSON).unwrap();
        assert_eq!(
            (config.small_blind, config.big_blind, config.initial_chips),
            (10, 20, 5000)
        );
        assert_eq!(
            (
                config.min_player_count,
                config.default_player_count,
                config.max_player_count
            ),
            (2, 5, 8)
        );
        assert_eq!(config.action_timeout_seconds, 60);
        for count in [2, 8] {
            let game = crate::Game::new(&config, count, 42).unwrap();
            let view = game.observation(0);
            assert_eq!(view.pot, 30);
            assert_eq!(view.current_bet, 20);
            assert_eq!(
                view.seats
                    .iter()
                    .map(|seat| seat.stack + seat.hand_paid)
                    .sum::<u32>(),
                u32::from(count) * 5000
            );
        }
        for count in [1, 9] {
            assert!(crate::Game::new(&config, count, 42).is_err());
        }
        let mut changed = config.clone();
        changed.small_blind = 5;
        changed.big_blind = 10;
        changed.initial_chips = 2000;
        let original = crate::Game::new(&config, 2, 42).unwrap();
        let game = crate::Game::new(&changed, 2, 42).unwrap();
        assert_eq!(original.observation(0).current_bet, 20);
        assert_eq!(game.observation(0).current_bet, 10);
    }

    #[test]
    fn test_invalid_configuration() {
        let base: serde_json::Value = serde_json::from_str(JSON).unwrap();
        for (key, value) in [
            ("small_blind", serde_json::json!(0)),
            ("big_blind", serde_json::json!(5)),
            ("chip_unit", serde_json::json!(2)),
            ("default_player_count", serde_json::json!(9)),
            ("max_player_count", serde_json::json!(23)),
            ("initial_chips", serde_json::json!(u32::MAX)),
            ("action_timeout_seconds", serde_json::json!(0)),
            ("ruleset_id", serde_json::json!("other")),
            ("small_blind", serde_json::json!(1.5)),
        ] {
            let mut bad = base.clone();
            bad[key] = value;
            assert!(GameConfig::from_json(&bad.to_string()).is_err(), "{key}");
        }
        let mut missing = base.clone();
        missing.as_object_mut().unwrap().remove("big_blind");
        assert!(GameConfig::from_json(&missing.to_string()).is_err());
        assert!(GameConfig::from_json("{").is_err());
    }
}
