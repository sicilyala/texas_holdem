use std::env;
use std::path::PathBuf;

use poker_server::{router, store::Store};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let address = env::var("POKER_LISTEN_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".into());
    let listener = TcpListener::bind(address).await?;
    let path = PathBuf::from(
        env::var_os("POKER_DATABASE_PATH").unwrap_or_else(|| "output/poker.sqlite3".into()),
    );
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let app = router(Store::open(path)?);
    println!(
        "poker-server listening on http://{}",
        listener.local_addr()?
    );

    axum::serve(listener, app).await?;
    Ok(())
}
