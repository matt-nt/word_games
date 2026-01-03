FROM rust:latest as builder

RUN USER=root cargo new --bin word_games
WORKDIR /word_games

COPY ./Cargo.lock ./Cargo.lock
COPY ./Cargo.toml ./Cargo.toml

RUN cargo build --release
RUN rm src/*.rs

COPY ./src ./src

RUN rm ./target/release/deps/word_games*
RUN cargo build --release

FROM rust:bookworm

COPY --from=builder /word_games/target/release/word_games .

ENTRYPOINT ["./word_games"]
