use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::{params, Connection, OptionalExtension};

use crate::errors::DatabaseError;
use crate::models::{UserGameState, UserRow};
use crate::token::create_token;

pub type DbPool = Pool<SqliteConnectionManager>;

pub fn init_pool(path: &str) -> DbPool {
    let manager = SqliteConnectionManager::file(path);
    let pool = Pool::new(manager).expect("failed to create db pool");

    {
        let conn = pool.get().expect("failed to get db connection");
        run_migrations(&conn).expect("failed to migrate");
    }

    pool
}

fn run_migrations(conn: &Connection) -> Result<(), DatabaseError> {
    conn.execute_batch(
        r#"
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS users (
            stale_token TEXT PRIMARY KEY,
            fresh_token TEXT NOT NULL,
            game_state  TEXT NOT NULL
        );

        -- Helps ensure rotated token uniqueness (not strictly required but sane)
        CREATE UNIQUE INDEX IF NOT EXISTS idx_users_fresh_token ON users(fresh_token);

        CREATE TABLE IF NOT EXISTS game_cache (
            day_id TEXT PRIMARY KEY,
            game_cache TEXT NOT NULL
        );
        "#,
    )?;
    Ok(())
}

pub fn create_user(conn: &Connection) -> Result<UserRow, DatabaseError> {
    let stale = create_token();
    let fresh = create_token();
    let state = UserGameState::default();
    let json = serde_json::to_string(&state)
        .map_err(|e| DatabaseError::GameStateParseError(e.to_string()))?;

    conn.execute(
        "INSERT INTO users (stale_token, fresh_token, game_state) VALUES (?1, ?2, ?3)",
        params![stale, fresh, json],
    )?;

    Ok(UserRow {
        stale_token: stale,
        fresh_token: fresh,
        game_state: state,
    })
}

pub fn get_user_by_tokens(
    conn: &Connection,
    stale_token: &str,
    fresh_token: &str,
) -> Result<UserRow, DatabaseError> {
    let row = conn
        .query_row(
            r#"
            SELECT stale_token, fresh_token, game_state
            FROM users
            WHERE stale_token = ?1 AND fresh_token = ?2
            "#,
            params![stale_token, fresh_token],
            |row| {
                let stale: String = row.get(0)?;
                let fresh: String = row.get(1)?;
                let json: String = row.get(2)?;
                Ok((stale, fresh, json))
            },
        )
        .optional()?;

    let Some((stale, fresh, json)) = row else {
        return Err(DatabaseError::InvalidTokens);
    };

    let state: UserGameState =
        serde_json::from_str(&json).map_err(|e| DatabaseError::GameStateParseError(e.to_string()))?;

    Ok(UserRow {
        stale_token: stale,
        fresh_token: fresh,
        game_state: state,
    })
}


pub fn update_user_game_state(
    conn: &mut Connection,
    stale_token: &str,
    current_fresh_token: &str,
    new_state: &UserGameState,
) -> Result<String, DatabaseError> {
    let tx = conn.transaction()?;

    let exists: Option<i64> = tx
        .query_row(
            "SELECT 1 FROM users WHERE stale_token = ?1 AND fresh_token = ?2",
            params![stale_token, current_fresh_token],
            |row| row.get(0),
        )
        .optional()?;

    if exists.is_none() {
        return Err(DatabaseError::InvalidTokens);
    }

    let new_fresh = create_token();
    let json = serde_json::to_string(new_state)
        .map_err(|e| DatabaseError::GameStateParseError(e.to_string()))?;

    let changed = tx.execute(
        r#"
        UPDATE users
        SET fresh_token = ?1, game_state = ?2
        WHERE stale_token = ?3 AND fresh_token = ?4
        "#,
        params![new_fresh, json, stale_token, current_fresh_token],
    )?;

    if changed != 1 {
        return Err(DatabaseError::InvalidTokens);
    }

    tx.commit()?;
    Ok(new_fresh)
}

pub fn store_game_cache_json(conn: &Connection, day_id: &str, json: &str) -> Result<(), DatabaseError> {
    conn.execute(
        r#"
        INSERT INTO game_cache (day_id, game_cache) VALUES (?1, ?2)
        ON CONFLICT(day_id) DO UPDATE SET game_cache = excluded.game_cache
        "#,
        params![day_id, json],
    )?;
    Ok(())
}

pub fn get_game_cache_json(conn: &Connection, day_id: &str) -> Result<Option<String>, DatabaseError> {
    let json = conn
        .query_row(
            "SELECT game_cache FROM game_cache WHERE day_id = ?1",
            params![day_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(json)
}
