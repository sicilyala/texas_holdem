mod protocol;
mod session;
pub mod store;
mod table;

use axum::extract::rejection::JsonRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

use protocol::{ClientFrame, Create, Failure, NextHand, RequestId};
use session::Service;
use store::Store;

pub fn router(store: Store, config: poker_core::GameConfig) -> Router {
    let public_config = config.clone();
    Router::new()
        .route(
            "/api/config",
            get(move || {
                let config = public_config.clone();
                async move { Json(config) }
            }),
        )
        .route("/api/health", get(async || Json(poker_core::health())))
        .route("/api/games", post(create))
        .route("/api/games/{id}/join", post(join))
        .route("/api/games/{id}/start", post(start))
        .route("/api/games/{id}/restart", post(restart))
        .route("/api/games/{id}", get(view))
        .route("/api/games/{id}/hands/{hand_id}", get(history))
        .route("/ws/games/{id}", get(connect))
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response
                    .headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
                response
            },
        ))
        .with_state(Service::new(store, config))
}

// SQLite and its serial commit run off the socket/timer executor.
async fn blocking<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|_| Failure::internal())?
}

fn credential(headers: &HeaderMap) -> Result<String, Failure> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, token)| scheme.eq_ignore_ascii_case("Bearer") && !token.is_empty())
        .map(|(_, token)| token.to_owned())
        .ok_or_else(Failure::unauthorized)
}

type Body<T> = Result<Json<T>, JsonRejection>;

async fn create(
    State(service): State<Service>,
    body: Body<Create>,
) -> Result<impl IntoResponse, Failure> {
    let Json(request) = body.map_err(|_| Failure::bad_request())?;
    let response = blocking(move || service.create(request)).await?;
    Ok((StatusCode::CREATED, Json(response)))
}

async fn join(
    State(service): State<Service>,
    Path(id): Path<String>,
    body: Body<RequestId>,
) -> Result<impl IntoResponse, Failure> {
    let Json(request) = body.map_err(|_| Failure::bad_request())?;
    let response = blocking(move || service.join(&id, request)).await?;
    Ok((StatusCode::CREATED, Json(response)))
}

async fn start(
    State(service): State<Service>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body<RequestId>,
) -> Result<Json<Value>, Failure> {
    let token = credential(&headers)?;
    let Json(request) = body.map_err(|_| Failure::bad_request())?;
    blocking(move || service.start(&id, &token, request))
        .await
        .map(Json)
}

async fn restart(
    State(service): State<Service>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body<NextHand>,
) -> Result<Json<Value>, Failure> {
    let token = credential(&headers)?;
    let Json(request) = body.map_err(|_| Failure::bad_request())?;
    blocking(move || service.restart(&id, &token, request))
        .await
        .map(Json)
}

async fn view(
    State(service): State<Service>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, Failure> {
    let token = credential(&headers)?;
    blocking(move || service.view(&id, &token)).await.map(Json)
}

async fn history(
    State(service): State<Service>,
    Path((id, hand)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Json<Value>, Failure> {
    let token = credential(&headers)?;
    let hand: i64 = hand.parse().map_err(|_| Failure::bad_request())?;
    let hand = u64::try_from(hand).map_err(|_| Failure::bad_request())?;
    blocking(move || service.history(&id, &token, hand))
        .await
        .map(Json)
}

async fn connect(
    State(service): State<Service>,
    Path(id): Path<String>,
    upgrade: WebSocketUpgrade,
) -> Response {
    upgrade.on_upgrade(move |socket| websocket(service, id, socket))
}

async fn send(socket: &mut WebSocket, value: Value) -> bool {
    socket
        .send(Message::Text(value.to_string().into()))
        .await
        .is_ok()
}

async fn receive(socket: &mut WebSocket) -> Option<Result<ClientFrame, Failure>> {
    loop {
        match socket.recv().await?.ok()? {
            Message::Text(text) => {
                return Some(serde_json::from_str(&text).map_err(|_| Failure::bad_request()));
            }
            Message::Close(_) => return None,
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Binary(_) => return Some(Err(Failure::bad_request())),
        }
    }
}

async fn websocket(service: Service, id: String, mut socket: WebSocket) {
    let Some(first) = receive(&mut socket).await else {
        return;
    };
    let Ok(ClientFrame::Authenticate { seat_token }) = first else {
        send(&mut socket, Failure::unauthorized().frame(None)).await;
        return;
    };
    let subscribe = || {
        let (service, id, token) = (service.clone(), id.clone(), seat_token.clone());
        blocking(move || service.subscribe(&id, &token))
    };
    let mut connection = match subscribe().await {
        Ok(connection) => connection,
        Err(error) => {
            send(&mut socket, error.frame(None)).await;
            return;
        }
    };
    if !send(
        &mut socket,
        json!({"type":"snapshot","view":connection.view}),
    )
    .await
    {
        return;
    }
    loop {
        tokio::select! {
            // Deliver a confirmed turn before reading a subsequent command for the same seat.
            biased;
            update = connection.updates.recv() => {
                match update {
                    Ok(update) => {
                        if let Some(events) = update.events.get(connection.seat)
                            && !events.is_empty()
                            && !send(&mut socket, json!({"type":"events","state_version":update.version,"events":events})).await {
                                return;
                        }
                        if !send(&mut socket, json!({"type":"snapshot","view":update.views[connection.seat]})).await { return }
                    }
                    Err(RecvError::Lagged(_)) => {
                        let Ok(fresh) = subscribe().await else { return };
                        connection = fresh;
                        if !send(&mut socket, json!({"type":"snapshot","view":connection.view})).await { return }
                    }
                    Err(RecvError::Closed) => return,
                }
            }
            frame = receive(&mut socket) => {
                let Some(frame) = frame else { return };
                let response = match frame {
                    Ok(ClientFrame::Action(action)) => {
                        let request_id = action.request_id.clone();
                        let (service, id, seat, at) = (service.clone(), id.clone(), connection.seat, Instant::now());
                        blocking(move || service.play(&id, seat, action, at)).await
                            .unwrap_or_else(|err| err.frame(Some(&request_id)))
                    }
                    Ok(ClientFrame::Authenticate { .. }) => Failure::bad_request().frame(None),
                    Err(error) => error.frame(None),
                };
                if !send(&mut socket, response).await { return }
            }
        }
    }
}
