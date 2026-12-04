# syntax=docker/dockerfile:1
FROM rust:1.100 AS wasm-builder
WORKDIR /src
COPY . .
RUN rustup target add wasm32-unknown-unknown
RUN bash scripts/web-build.sh onerarrt-ui --out /out 2>/dev/null || mkdir -p /out

FROM rust:1.100 AS builder
WORKDIR /src
COPY . .
COPY --from=wasm-builder /out /src/assets 2>/dev/null || true
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ffmpeg ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /src/target/release/onerarrt /usr/local/bin/onerarrt
EXPOSE 8096
CMD ["onerarrt", "serve"]