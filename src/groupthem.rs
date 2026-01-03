use std::collections::{HashSet};

use chrono::{Duration, Local};
use html_escape::decode_html_entities;
use regex::Regex;
use serde::{Deserialize, Serialize};

use actix_web::web;

use crate::{
    db,
    errors::{ApiError, GameError},
    game::Game,
};

static MAXIMUM_BAD_GUESSES: u8 = 4;
static GROUPS: u8 = 4;
static ITEMS_PER_GROUP: usize = 4;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Hash)]
pub enum Ranking {
    Easy,
    Medium,
    Hard,
    VeryDifficult,
}
impl Ranking {
    pub fn from_index(index: usize) -> Self {
        match index {
            0 => Ranking::Easy,
            1 => Ranking::Medium,
            2 => Ranking::Hard,
            3 => Ranking::VeryDifficult,
            _ => Ranking::Easy,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Hash)]
pub struct Group {
    pub name: String,
    pub ranking: Ranking,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Hash)]
pub struct Word {
    pub text: String,
    pub group: Group,
}
impl Word {
    pub fn try_from(text: &str, all: &[Word]) -> Result<Self, GameError> {
        all.iter()
            .find(|w| w.text == text)
            .cloned()
            .ok_or_else(|| GameError::InvalidGuess(format!("`{}` is not a valid word", text)))
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GroupResult {
    pub words: Vec<Word>,
    pub color: (u8, u8, u8),
}
impl GroupResult {
    pub fn is_group(&self) -> bool {
        self.words.iter().all(|w| w.group == self.words[0].group)
    }

    pub fn word_set(&self) -> HashSet<String> {
        self.words.iter().map(|w| w.text.clone()).collect()
    }
}

fn stable_day_id(date_offset: usize) -> String {
    let date = Local::now() - Duration::days(date_offset.min(365) as i64);
    date.format("%Y-%m-%d").to_string()
}

fn remove_unwanted_characters(input: &str) -> String {
    input
        .chars()
        .filter(|&c| c.is_ascii() || (c as u32) <= 0xFFFF)
        .collect()
}

fn fnv1a64(s: &str) -> u64 {
    const OFFSET: u64 = 14695981039346656037;
    const PRIME: u64 = 1099511628211;
    let mut h = OFFSET;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(PRIME);
    }
    h
}

fn mix_color(words: &[Word]) -> (u8, u8, u8) {
    let mut acc = 0u64;
    for w in words {
        acc ^= fnv1a64(&w.text);
        acc = acc.rotate_left(13).wrapping_mul(0x9E3779B97F4A7C15);
    }
    ((acc & 0xFF) as u8, ((acc >> 8) & 0xFF) as u8, ((acc >> 16) & 0xFF) as u8)
}

pub async fn get_words_cached(
    pool: web::Data<db::DbPool>,
    date_offset: usize,
) -> Result<Vec<Word>, ApiError> {
    let day_id = stable_day_id(date_offset);

    let pool2 = pool.clone();
    let day_id2 = day_id.clone();
    if let Some(json) = web::block(move || {
        let conn = pool2.get().map_err(|e| ApiError::Internal(e.to_string()))?;
        db::get_game_cache_json(&conn, &day_id2).map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::Internal(format!("DB worker error: {e}")))?? {
        if let Ok((_groups, words)) = serde_json::from_str::<(Vec<Group>, Vec<Word>)>(&json) {
            return Ok(words);
        }
    }

    let date = Local::now() - Duration::days(date_offset.min(365) as i64);
    let date_formatted = date
        .format("%B-%e-%Y")
        .to_string()
        .to_lowercase()
        .replace("- ", "-")
        .trim()
        .to_string();

    let url = format!(
        "https://www.connections-answer.com/posts/nyt-connections-answer-hint-{}",
        date_formatted
    );

    let response = reqwest::get(&url)
        .await
        .map_err(|e| GameError::NetworkError(e.to_string()))?
        .text()
        .await
        .map_err(|e| GameError::NetworkError(e.to_string()))?;

    let marker = "<h2 id=what-is-the-answer-to-connections-today>";
    let Some((_, after)) = response.split_once(marker) else {
        return Err(GameError::NetworkError("Upstream HTML marker not found".to_string()).into());
    };

    let start = after
        .find("<ul>")
        .ok_or_else(|| GameError::NetworkError("Upstream HTML <ul> not found".to_string()))?;
    let end = after
        .find("</ul>")
        .ok_or_else(|| GameError::NetworkError("Upstream HTML </ul> not found".to_string()))?;
    let sliced = &after[start..end];

    let re = Regex::new(r"<font[^>]*>(.*?)</font>")
        .map_err(|e| GameError::NetworkError(e.to_string()))?;

    let mut words = Vec::new();
    let mut groups = Vec::new();

    for (i, caps) in re.captures_iter(sliced).enumerate() {
        let Some(matched) = caps.get(1) else { continue };
        let cleaned_text = remove_unwanted_characters(matched.as_str());

        groups.push(Group {
            name: "Unknown".to_string(),
            ranking: Ranking::from_index(i),
        });

        let group_words = cleaned_text.split(',').map(|w| Word {
            text: decode_html_entities(w.trim().to_lowercase().as_str()).to_string(),
            group: groups[i].clone(),
        });

        words.extend(group_words);
    }

    if groups.len() != 4 || words.len() != 16 {
        return Err(GameError::NetworkError(format!(
            "Upstream parse produced {} groups and {} words; expected 4 and 16",
            groups.len(),
            words.len()
        )).into());
    }

    words.sort_by_key(|w| fnv1a64(&w.text));

    if let Ok(json) = serde_json::to_string(&(groups.clone(), words.clone())) {
        let pool3 = pool.clone();
        let day_id3 = day_id.clone();
        let _ = web::block(move || {
            let conn = pool3.get().map_err(|e| ApiError::Internal(e.to_string()))?;
            db::store_game_cache_json(&conn, &day_id3, &json).map_err(ApiError::from)
        })
        .await;
    }

    Ok(words)
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GroupThem {
    pub guesses: Vec<GroupResult>,
    pub available_words: Vec<Word>,
}

impl Default for GroupThem {
    fn default() -> Self {
        GroupThem {
            guesses: Vec::new(),
            available_words: Vec::new(),
        }
    }
}

impl GroupThem {
    pub fn ensure_words(&mut self, words: &[Word]) {
        if self.available_words.is_empty() {
            self.available_words = words.to_vec();
        }
    }

    fn count_bad_guesses(&self) -> u8 {
        self.guesses.iter().filter(|g| !g.is_group()).count() as u8
    }

    fn count_good_guesses(&self) -> u8 {
        self.guesses.iter().filter(|g| g.is_group()).count() as u8
    }

    fn good_used_words(&self) -> HashSet<String> {
        self.guesses
            .iter()
            .filter(|g| g.is_group())
            .flat_map(|g| g.words.iter().map(|w| w.text.clone()))
            .collect()
    }
}

impl Game<Vec<String>, Vec<Word>> for GroupThem {
    type State = Self;
    type GameError = GameError;
    type GameResult = Vec<Word>;

    fn process(&self, guess: Vec<Word>) -> Result<Self::GameResult, Self::GameError> {
        if guess.iter().all(|w| w.group == guess[0].group) {
            let available_words: Vec<Word> = self
                .available_words
                .iter()
                .filter(|w| !guess.iter().any(|g| g.text == w.text))
                .cloned()
                .collect();
            Ok(available_words)
        } else {
            Ok(self.available_words.clone())
        }
    }

    fn clean(&self, guess: Vec<String>) -> Result<Vec<Word>, Self::GameError> {
        let guess_set: HashSet<String> = guess
            .iter()
            .map(|g| g.trim().to_lowercase())
            .collect();

        if guess_set.len() != ITEMS_PER_GROUP {
            return Err(GameError::InvalidGuess("You have to guess 4 distinct words".to_string()));
        }
        if self.count_good_guesses() == GROUPS {
            return Err(GameError::GameOver);
        }
        if self.count_bad_guesses() >= MAXIMUM_BAD_GUESSES {
            return Err(GameError::MaximumGuesses);
        }

        let words = guess_set
            .iter()
            .map(|g| Word::try_from(g, &self.available_words))
            .collect::<Result<Vec<Word>, GameError>>()?;

        let used = self.good_used_words();
        if words.iter().any(|w| used.contains(&w.text)) {
            return Err(GameError::InvalidGuess("Word already used in a correct group".to_string()));
        }

        let new_set: HashSet<String> = words.iter().map(|w| w.text.clone()).collect();
        if self.guesses.iter().any(|g| g.word_set() == new_set) {
            return Err(GameError::InvalidGuess("Guess already made.".to_string()));
        }

        Ok(words)
    }

    fn guess(&self, guess: Vec<String>) -> Result<Self::State, Self::GameError> {
        let words = self.clean(guess)?;
        let available_words = self.process(words.clone())?;

        let mut new_guesses = self.guesses.clone();
        new_guesses.push(GroupResult {
            color: mix_color(&words),
            words,
        });

        Ok(GroupThem {
            guesses: new_guesses,
            available_words,
        })
    }
}
