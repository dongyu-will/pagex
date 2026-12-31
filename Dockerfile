FROM rust:1-slim-bookworm AS build
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY vendor/krilla ./vendor/krilla
COPY src ./src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo build --release --locked --bin pagex

FROM debian:bookworm-slim
COPY --from=build /build/target/release/pagex /usr/local/bin/pagex
ENV PAGEX_BIND=0.0.0.0 PAGEX_RESOURCES=/resources
USER 65532:65532
EXPOSE 8787
ENTRYPOINT ["/usr/local/bin/pagex"]
