use schemars::{schema_for, JsonSchema};
use serde::{Deserialize, Serialize};

use crate::{groupthem::GroupThem, wordguess::WordGuess};

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct GroupThemRequest {
    pub guess: Vec<String>,
}
impl GroupThemRequest {
    pub fn schema() -> Result<String, crate::errors::ApiError> {
        serde_json::to_string_pretty(&schema_for!(GroupThemRequest))
            .map_err(|e| crate::errors::ApiError::Internal(e.to_string()))
    }
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct WordGuessRequest {
    pub guess: String,
}
impl WordGuessRequest {
    pub fn schema() -> Result<String, crate::errors::ApiError> {
        serde_json::to_string_pretty(&schema_for!(WordGuessRequest))
            .map_err(|e| crate::errors::ApiError::Internal(e.to_string()))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UserGameState {
    pub word_guess: WordGuess,
    pub group_them: GroupThem,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UserRow {
    pub stale_token: String,
    pub fresh_token: String,
    pub game_state: UserGameState,
}
