use serde::{Deserialize, Serialize};

pub mod cards;
pub mod config;
mod game;
pub use config::GameConfig;
pub mod hand_eval;
pub mod settlement;

pub use game::*;

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthStatus {
    pub protocol_version: u32,
}

pub const fn protocol_version() -> u32 {
    PROTOCOL_VERSION
}

pub const fn health() -> HealthStatus {
    HealthStatus {
        protocol_version: PROTOCOL_VERSION,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_expected_protocol_version() {
        assert_eq!(protocol_version(), 1);
        assert_eq!(
            health(),
            HealthStatus {
                protocol_version: 1
            }
        );
    }
}
