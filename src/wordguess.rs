use core::fmt;
use serde::{Deserialize, Serialize};

use crate::{errors::GameError, game::Game};

static WORD_OF_THE_DAY: &str = "orate";
static MAXIMUM_GUESSES: usize = 6;
static LETTERS: usize = 5;

fn word_of_the_day() -> String {
    WORD_OF_THE_DAY.to_string()
}

#[derive(PartialEq, Debug, Serialize, Deserialize, Clone)]
enum Condition {
    NotFound,
    Misplaced,
    Correct,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct Letter {
    value: char,
    condition: Condition,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct WordResult {
    letters: Vec<Letter>,
}

impl fmt::Display for WordResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for letter in &self.letters {
            write!(f, "{}", letter.value)?;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct WordGuess {
    pub guesses: Vec<WordResult>,
    pub answer: String,
    pub maximum_guesses: usize,
}

impl Default for WordGuess {
    fn default() -> Self {
        WordGuess {
            guesses: Vec::new(),
            answer: word_of_the_day(),
            maximum_guesses: MAXIMUM_GUESSES,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct WordGuessPublic<'a> {
    pub guesses: &'a [WordResult],
    pub maximum_guesses: usize,
}

impl WordGuess {
    pub fn public(&self) -> WordGuessPublic<'_> {
        WordGuessPublic {
            guesses: &self.guesses,
            maximum_guesses: self.maximum_guesses,
        }
    }

    fn is_won(&self) -> bool {
        self.guesses
            .iter()
            .any(|g| g.to_string().to_lowercase() == self.answer)
    }

    fn score_guess(&self, guess: &str) -> WordResult {
        let answer_chars: Vec<char> = self.answer.chars().collect();
        let guess_chars: Vec<char> = guess.chars().collect();

        let mut conditions = vec![Condition::NotFound; LETTERS];

        use std::collections::HashMap;
        let mut remaining: HashMap<char, usize> = HashMap::new();

        for i in 0..LETTERS {
            if guess_chars[i] == answer_chars[i] {
                conditions[i] = Condition::Correct;
            } else {
                *remaining.entry(answer_chars[i]).or_insert(0) += 1;
            }
        }

        for i in 0..LETTERS {
            if matches!(conditions[i], Condition::Correct) {
                continue;
            }
            let c = guess_chars[i];
            if let Some(n) = remaining.get_mut(&c) {
                if *n > 0 {
                    conditions[i] = Condition::Misplaced;
                    *n -= 1;
                }
            }
        }

        let letters = guess_chars
            .into_iter()
            .zip(conditions.into_iter())
            .map(|(value, condition)| Letter { value, condition })
            .collect();

        WordResult { letters }
    }
}

impl Game<&str, String> for WordGuess {
    type State = Self;
    type GameError = GameError;
    type GameResult = WordResult;

    fn clean(&self, guess: &str) -> Result<String, Self::GameError> {
        if self.guesses.len() >= self.maximum_guesses {
            return Err(GameError::MaximumGuesses);
        }
        if self.is_won() {
            return Err(GameError::GameOver);
        }

        let g = guess.trim().to_lowercase();

        if g.chars().count() != LETTERS {
            return Err(GameError::InvalidGuess("Guess must be 5 letters".to_string()));
        }
        if !g.chars().all(char::is_alphabetic) {
            return Err(GameError::InvalidGuess("Guess must be a word".to_string()));
        }
        if self.guesses.iter().any(|x| x.to_string() == g) {
            return Err(GameError::InvalidGuess("Guess already made.".to_string()));
        }

        Ok(g)
    }

    fn process(&self, guess: String) -> Result<Self::GameResult, Self::GameError> {
        Ok(self.score_guess(&guess))
    }

    fn guess(&self, guess: &str) -> Result<Self::State, Self::GameError> {
        let cleaned = self.clean(guess)?;
        let result = self.process(cleaned)?;

        let mut new_guesses = self.guesses.clone();
        new_guesses.push(result);

        Ok(WordGuess {
            guesses: new_guesses,
            maximum_guesses: self.maximum_guesses,
            answer: self.answer.clone(),
        })
    }
}
