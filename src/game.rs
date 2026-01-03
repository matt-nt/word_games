pub trait Game<Guess, Cleaned> {
    type State;
    type GameError;
    type GameResult;

    fn clean(&self, guess: Guess) -> Result<Cleaned, Self::GameError>;
    fn process(&self, guess: Cleaned) -> Result<Self::GameResult, Self::GameError>;
    fn guess(&self, guess: Guess) -> Result<Self::State, Self::GameError>;
}
