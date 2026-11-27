use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    Json(serde_json::Error),
    LockPoisoned,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sqlite(error) => write!(formatter, "SQLite operation failed: {error}"),
            Self::Json(error) => write!(formatter, "invalid saved JSON: {error}"),
            Self::LockPoisoned => formatter.write_str("SQLite connection lock poisoned"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

pub struct Store {
    connection: Mutex<Connection>,
}

pub struct HistoryWrite {
    pub hand_id: u64,
    pub seat: usize,
    pub view: Value,
}

pub struct ReceiptWrite {
    pub scope: String,
    pub request_id: String,
    pub request: Value,
    pub response: Value,
}

pub struct StoredReceipt {
    pub request: Value,
    pub response: Value,
}

pub struct StoredGame {
    pub status: String,
    pub snapshot: Value,
}

impl Store {
    /// Opens the archive for one server process and closes unfinished records from its predecessor.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::initialize(Connection::open(path)?)
    }

    pub fn memory() -> Result<Self, StoreError> {
        Self::initialize(Connection::open_in_memory()?)
    }

    fn initialize(mut connection: Connection) -> Result<Self, StoreError> {
        connection.busy_timeout(Duration::from_millis(250))?;
        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
        let transaction = connection.transaction()?;
        transaction.execute_batch(
            "CREATE TABLE IF NOT EXISTS games (
                id TEXT PRIMARY KEY,
                status TEXT NOT NULL CHECK (status IN ('lobby', 'active', 'paused', 'finished', 'interrupted')),
                snapshot TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS hand_views (
                game_id TEXT NOT NULL REFERENCES games(id),
                hand_id INTEGER NOT NULL,
                seat INTEGER NOT NULL,
                view TEXT NOT NULL,
                PRIMARY KEY (game_id, hand_id, seat)
            );
            CREATE TABLE IF NOT EXISTS receipts (
                scope TEXT NOT NULL,
                request_id TEXT NOT NULL,
                request TEXT NOT NULL,
                response TEXT NOT NULL,
                PRIMARY KEY (scope, request_id)
            );
            UPDATE games SET status = 'interrupted' WHERE status IN ('lobby', 'active', 'paused');",
        )?;
        transaction.commit()?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn connection(&self) -> Result<MutexGuard<'_, Connection>, StoreError> {
        self.connection.lock().map_err(|_| StoreError::LockPoisoned)
    }

    pub fn save(
        &self,
        game_id: &str,
        status: &str,
        snapshot: &Value,
        histories: &[HistoryWrite],
        receipt: Option<&ReceiptWrite>,
    ) -> Result<(), StoreError> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO games (id, status, snapshot) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET status = excluded.status, snapshot = excluded.snapshot",
            params![game_id, status, serde_json::to_string(snapshot)?],
        )?;
        {
            let mut statement = transaction.prepare_cached(
                "INSERT INTO hand_views (game_id, hand_id, seat, view) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(game_id, hand_id, seat) DO UPDATE SET view = excluded.view",
            )?;
            for history in histories {
                statement.execute(params![
                    game_id,
                    history.hand_id,
                    history.seat,
                    serde_json::to_string(&history.view)?,
                ])?;
            }
        }
        if let Some(receipt) = receipt {
            transaction.execute(
                "INSERT INTO receipts (scope, request_id, request, response) VALUES (?1, ?2, ?3, ?4)",
                params![
                    receipt.scope,
                    receipt.request_id,
                    serde_json::to_string(&receipt.request)?,
                    serde_json::to_string(&receipt.response)?,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn load_game(&self, id: &str) -> Result<Option<StoredGame>, StoreError> {
        self.connection()?
            .query_row(
                "SELECT status, snapshot FROM games WHERE id = ?1",
                [id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?
            .map(|(status, snapshot)| {
                Ok(StoredGame {
                    status,
                    snapshot: serde_json::from_str(&snapshot)?,
                })
            })
            .transpose()
    }

    pub fn load_hand(
        &self,
        id: &str,
        hand_id: u64,
        seat: usize,
    ) -> Result<Option<Value>, StoreError> {
        self.connection()?
            .query_row(
                "SELECT view FROM hand_views WHERE game_id = ?1 AND hand_id = ?2 AND seat = ?3",
                params![id, hand_id, seat],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .map(|view| serde_json::from_str(&view).map_err(StoreError::from))
            .transpose()
    }

    pub fn load_receipt(
        &self,
        scope: &str,
        request_id: &str,
    ) -> Result<Option<StoredReceipt>, StoreError> {
        self.connection()?
            .query_row(
                "SELECT request, response FROM receipts WHERE scope = ?1 AND request_id = ?2",
                params![scope, request_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?
            .map(|(request, response)| {
                Ok(StoredReceipt {
                    request: serde_json::from_str(&request)?,
                    response: serde_json::from_str(&response)?,
                })
            })
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn test_duplicate_receipt_rolls_back_snapshot_and_history() {
        let store = Store::memory().unwrap();
        let receipt = ReceiptWrite {
            scope: "game:seat".into(),
            request_id: "action".into(),
            request: json!({"type": "CALL"}),
            response: json!({"state_version": 2}),
        };
        store
            .save("game", "active", &json!(2), &[], Some(&receipt))
            .unwrap();
        let histories = [HistoryWrite {
            hand_id: 1,
            seat: 0,
            view: json!(["payout"]),
        }];
        assert!(
            store
                .save("game", "finished", &json!(3), &histories, Some(&receipt))
                .is_err()
        );
        let saved = store.load_game("game").unwrap().unwrap();
        assert_eq!(saved.status, "active");
        assert_eq!(saved.snapshot, json!(2));
        assert_eq!(store.load_hand("game", 1, 0).unwrap(), None);
        let saved_receipt = store.load_receipt("game:seat", "action").unwrap().unwrap();
        assert_eq!(saved_receipt.request, receipt.request);
        assert_eq!(saved_receipt.response, receipt.response);
    }

    #[test]
    fn test_archive_on_open_keeps_per_seat_history() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("test.sqlite3");
        let store = Store::open(&path).unwrap();
        for (id, status) in [
            ("open", "lobby"),
            ("playing", "active"),
            ("done", "finished"),
        ] {
            let history = HistoryWrite {
                hand_id: 1,
                seat: 0,
                view: json!(["As", "Kd"]),
            };
            store
                .save(id, status, &json!({"state_version": 4}), &[history], None)
                .unwrap();
        }
        drop(store);

        for _ in 0..2 {
            let store = Store::open(&path).unwrap();
            for (id, status) in [
                ("open", "interrupted"),
                ("playing", "interrupted"),
                ("done", "finished"),
            ] {
                assert_eq!(store.load_game(id).unwrap().unwrap().status, status);
                assert_eq!(
                    store.load_hand(id, 1, 0).unwrap(),
                    Some(json!(["As", "Kd"]))
                );
                assert!(store.load_hand(id, 1, 1).unwrap().is_none());
            }
        }
    }
}
