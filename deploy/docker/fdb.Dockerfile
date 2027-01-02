# syntax=docker/dockerfile:1.7
# Opt-in Linux amd64 delivery image for a separately managed FoundationDB cluster.
FROM rust:1.99.1-trixie@sha256:8a4e90c7946b74626488b1446f712c0fe0ed1a596cbd3d871684bc9c5433ae07 AS build
ARG TARGETARCH
RUN test "$TARGETARCH" = amd64 && apt-get update && apt-get install -y --no-install-recommends libclang-dev cmake protobuf-compiler && rm -rf /var/lib/apt/lists/*
ADD --checksum=sha256:4d808af6dce1e5876d59bd8db691820096f206c3870e770fefac98a10b30aa40 https://github.com/apple/foundationdb/releases/download/7.3.79/libfdb_c.x86_64.so /usr/local/lib/libfdb_c.so
ENV LIBRARY_PATH=/usr/local/lib
WORKDIR /songbird
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/songbird/target,sharing=locked \
    cargo build --release --locked -p songbird-delivery --features foundationdb,jemalloc --bin songbird-delivery && \
    cp target/release/songbird-delivery /app

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:cc66d222f0a7ec996b78a99fe76a969bc80b539a5016ad866c14d1949bc6d0ab
COPY --from=build --chmod=0555 /usr/local/lib/libfdb_c.so /usr/local/lib/libfdb_c.so
ENV LD_LIBRARY_PATH=/usr/local/lib
COPY --from=build /app /app
USER nonroot:nonroot
ENTRYPOINT ["/app"]
