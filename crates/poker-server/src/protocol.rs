use axum::{Json, http::StatusCode, response::IntoResponse};
use poker_core::{Action, ActionSpec, Street};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

fn optional_player_count<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<u8>, D::Error> {
    u8::deserialize(input).map(Some)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Create {
    pub request_id: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_player_count"
    )]
    pub player_count: Option<u8>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RequestId {
    pub request_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NextHand {
    pub request_id: String,
    pub state_version: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Play {
    pub request_id: String,
    pub hand_id: u64,
    pub attempt_id: u32,
    pub street: Street,
    pub state_version: u64,
    pub action: Action,
}

pub(crate) fn valid_request_id(id: &str) -> bool {
    !id.is_empty() && id.chars().take(129).count() <= 128
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ClientFrame {
    Authenticate { seat_token: String },
    Action(Play),
}

#[derive(Debug)]
pub(crate) struct Failure {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: &'static str,
    pub legal_actions: Option<Vec<ActionSpec>>,
}

impl Failure {
    pub(crate) const fn new(status: StatusCode, code: &'static str, message: &'static str) -> Self {
        Self {
            status,
            code,
            message,
            legal_actions: None,
        }
    }

    pub(crate) fn bad_request() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Invalid request fields.",
        )
    }

    pub(crate) fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "A valid seat token is required.",
        )
    }

    pub(crate) fn conflict(code: &'static str, message: &'static str) -> Self {
        Self::new(StatusCode::CONFLICT, code, message)
    }

    pub(crate) fn unavailable() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "store_unavailable",
            "The server cannot confirm changes right now.",
        )
    }

    pub(crate) fn missing_game() -> Self {
        Self::new(StatusCode::NOT_FOUND, "game_not_found", "Game not found.")
    }

    pub(crate) fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "The server could not process this request.",
        )
    }

    pub(crate) fn frame(&self, request_id: Option<&str>) -> Value {
        let mut value = json!({"type":"error","code":self.code,"message":self.message});
        if let Some(id) = request_id.filter(|id| valid_request_id(id)) {
            value["request_id"] = json!(id);
        }
        if let Some(actions) = &self.legal_actions {
            value["legal_actions"] = json!(actions);
        }
        value
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> axum::response::Response {
        (self.status, Json(self.frame(None))).into_response()
    }
}
