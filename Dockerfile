# syntax=docker/dockerfile:1

# Builds naipes_server as a standalone workspace (docs/Cargo.standalone.toml),
# so the whole Uneven monorepo does not need to be in the build context.

# ---- Build stage ----
FROM rust:1.97-bookworm AS build

RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential \
        cmake \
        nasm \
        pkg-config \
        libasound2-dev \
        libudev-dev \
        libwayland-dev \
        libxkbcommon-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

COPY . naipes-bevy/
COPY docs/Cargo.standalone.toml Cargo.toml

RUN cargo build --release -p naipes_server

# ---- Runtime stage ----
FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
    && rm -rf /var/lib/apt/lists/*

COPY --from=build /build/target/release/naipes_server /usr/local/bin/naipes_server

ENV NAIPES_SERVER_PORT=25570 \
    NAIPES_HEALTH_PORT=25571 \
    NAIPES_TLS_PLAIN=1

EXPOSE 25570 25571

HEALTHCHECK --interval=10s --timeout=3s --start-period=5s --retries=5 \
    CMD curl -fsS http://127.0.0.1:25571/readyz || exit 1

USER nobody
CMD ["naipes_server"]
