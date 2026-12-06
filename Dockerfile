# syntax=docker/dockerfile:1

FROM rust:1-slim-bookworm AS builder
WORKDIR /src

COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim

COPY --from=builder /src/target/release/mini-redis /usr/local/bin/mini-redis

# The server keeps everything in memory and needs no writable files.
USER 10001:10001

ENV REDIS_ADDR=0.0.0.0:6379 \
    HTTP_ADDR=0.0.0.0:8080

EXPOSE 6379 8080

HEALTHCHECK --interval=10s --timeout=3s --start-period=3s --retries=3 \
    CMD ["mini-redis", "--health"]

ENTRYPOINT ["mini-redis"]
