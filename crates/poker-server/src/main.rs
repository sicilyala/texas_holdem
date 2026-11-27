use std::net::SocketAddr;

use axum::{Json, Router, routing::get};
use poker_core::{HealthStatus, health};
use tokio::net::TcpListener;

async fn api_health() -> Json<HealthStatus> {
    Json(health())
}

#[tokio::main]
async fn main() {
    let app = Router::new().route("/api/health", get(api_health));
    let addr: SocketAddr = "127.0.0.1:3000"
        .parse()
        .expect("valid loopback socket address");

    let listener = TcpListener::bind(addr)
        .await
        .expect("failed to bind TCP listener");
    println!("poker-server listening on http://{addr}");

    axum::serve(listener, app)
        .await
        .expect("server exited with error");
}
