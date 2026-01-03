use actix_web::{http::StatusCode, HttpResponse, ResponseError};
use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GameError {
    #[error("Maximum guesses reached")]
    MaximumGuesses,
    #[error("Game over")]
    GameOver,
    #[error("Invalid guess: {0}")]
    InvalidGuess(String),
    #[error("Network error: {0}")]
    NetworkError(String),
}

#[derive(Debug, Error)]
pub enum DatabaseError {
    #[error("SQLite error: {0}")]
    FromSQLError(#[from] rusqlite::Error),
    #[error("GameState parse error: {0}")]
    GameStateParseError(String),
    #[error("User not found / invalid tokens")]
    InvalidTokens,
}

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Internal(String),

    #[error(transparent)]
    Db(#[from] DatabaseError),

    #[error(transparent)]
    Game(#[from] GameError),

    #[error("{0}")]
    BadRequest(String),
}

impl From<actix_web::error::JsonPayloadError> for ApiError {
    fn from(e: actix_web::error::JsonPayloadError) -> Self {
        ApiError::BadRequest(e.to_string())
    }
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    error: &'a str,
}

impl ResponseError for ApiError {
    fn status_code(&self) -> StatusCode {
        match self {
            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,

            ApiError::Db(DatabaseError::InvalidTokens) => StatusCode::UNAUTHORIZED,
            ApiError::Db(DatabaseError::FromSQLError(_)) => StatusCode::INTERNAL_SERVER_ERROR,
            ApiError::Db(DatabaseError::GameStateParseError(_)) => StatusCode::INTERNAL_SERVER_ERROR,

            ApiError::Game(GameError::InvalidGuess(_)) => StatusCode::UNPROCESSABLE_ENTITY,
            ApiError::Game(GameError::MaximumGuesses) => StatusCode::CONFLICT,
            ApiError::Game(GameError::GameOver) => StatusCode::CONFLICT,
            ApiError::Game(GameError::NetworkError(_)) => StatusCode::BAD_GATEWAY,

            ApiError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error_response(&self) -> HttpResponse {
        HttpResponse::build(self.status_code()).json(ErrorBody { error: &self.to_string() })
    }
}
