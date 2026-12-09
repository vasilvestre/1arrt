# syntax=docker/dockerfile:1

# BuildKit cache mounts keep the cargo registry and the target dir between builds, so a
# source change recompiles only the crates it touched instead of the whole graph. The ids
# are fixed so every build of this file reuses the same caches, and `sharing=locked` stops
# two stages from writing one cache at once.

FROM rust:1.100 AS wasm-builder
WORKDIR /src
COPY . .
RUN rustup target add wasm32-unknown-unknown
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=wasm-target,target=/src/target,sharing=locked \
    bash scripts/web-build.sh onerarrt-ui --out /out 2>/dev/null || mkdir -p /out

FROM rust:1.100 AS builder
WORKDIR /src
COPY . .
COPY --from=wasm-builder /out /src/assets
# The binary is written inside the cache mount, which later layers cannot read, so copy it
# out in the same RUN.
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=release-target,target=/src/target,sharing=locked \
    cargo build --release \
    && cp target/release/onerarrt /usr/local/bin/onerarrt

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ffmpeg ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /usr/local/bin/onerarrt /usr/local/bin/onerarrt
EXPOSE 8096
CMD ["onerarrt", "serve"]
