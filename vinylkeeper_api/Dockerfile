# Build stage: the release binary. The image tag follows rust-toolchain.toml.
FROM rust:1.99-slim-trixie AS build

# A C compiler for AWS-LC (RS256 signatures) and libwebp (cover conversion), both built from source
RUN apt-get update && apt-get install -y --no-install-recommends gcc g++ make \
    && apt-get clean && rm -rf /var/lib/apt/lists/*

WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
# Embedded in the binary by sqlx::migrate!
COPY migrations migrations

# The registry and the build folder are cached between builds; the binary is copied out of the
# cache in the same step
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p vinylkeeper-api \
    && cp target/release/vinylkeeper-api /usr/local/bin/vinylkeeper-api

# Runtime stage: the binary alone on a slim Debian
FROM debian:trixie-slim

# Set timezone to Europe/Paris (the log lines carry the local offset)
ENV TZ=Europe/Paris
# ca-certificates: TLS to Discogs, Nominatim and SMTP checks the system roots
# tzdata: the zone rules read for the logs
# curl: the healthcheck
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tzdata curl \
    && ln -snf /usr/share/zoneinfo/$TZ /etc/localtime && echo $TZ > /etc/timezone \
    && apt-get clean && rm -rf /var/lib/apt/lists/*

# The image cache defaults to cache/images under this folder
WORKDIR /app
COPY --from=build /usr/local/bin/vinylkeeper-api /usr/local/bin/vinylkeeper-api

EXPOSE 8000

CMD ["vinylkeeper-api"]
