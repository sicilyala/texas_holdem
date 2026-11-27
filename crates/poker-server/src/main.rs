use std::env;
use std::path::PathBuf;

use poker_server::{router, store::Store};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config_path = env::var_os("POKER_CONFIG_PATH").unwrap_or_else(|| "config/game.json".into());
    let config = poker_core::GameConfig::from_json(
        &std::fs::read_to_string(&config_path).map_err(|error| {
            std::io::Error::other(format!(
                "Cannot read config {}: {error}",
                PathBuf::from(&config_path).display()
            ))
        })?,
    )
    .map_err(|error| {
        std::io::Error::other(format!(
            "Invalid config {}: {error}",
            PathBuf::from(&config_path).display()
        ))
    })?;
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
    let app = router(Store::open(path)?, config);
    println!(
        "poker-server listening on http://{}",
        listener.local_addr()?
    );

    axum::serve(listener, app).await?;
    Ok(())
}
