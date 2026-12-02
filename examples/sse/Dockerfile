# syntax=docker/dockerfile:1
#
# Build context is the flatbed repo root (see docker-compose.yml) because this
# example depends on ../../crates/flatbed by path. It has no schema, so the
# build needs no flatc.

FROM rust:1-bookworm AS builder
WORKDIR /src
COPY . .
RUN cargo build --release --manifest-path examples/sse/Cargo.toml

FROM debian:bookworm-slim
COPY --from=builder \
  /src/examples/sse/target/release/flatbed-example-sse \
  /usr/local/bin/app
EXPOSE 8080
CMD ["app"]
