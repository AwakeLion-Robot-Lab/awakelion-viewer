# syntax=docker/dockerfile:1

FROM rust:1-bookworm AS builder

RUN rustup target add wasm32-unknown-unknown \
    && cargo install --locked trunk

WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY aw_viewer/ aw_viewer/

RUN cd aw_viewer/viewer && trunk build --release
RUN cargo build --locked --release -p awakelion-server --bin awakelion-viewer

FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/awakelion-viewer /usr/local/bin/awakelion-viewer

EXPOSE 1234

ENTRYPOINT ["awakelion-viewer"]
