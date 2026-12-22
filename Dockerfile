FROM rust:1-slim-bookworm AS build
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends build-essential pkg-config \
    && rm -r /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY server server
COPY apps/desktop apps/desktop
RUN cargo build --locked --release -p rread-server

FROM debian:bookworm-slim
RUN install -d -m 0700 -o 10001 -g 10001 /library
COPY --from=build /src/target/release/rread-server /usr/local/bin/rread-server
ENV RREAD_BIND=0.0.0.0:8686 RREAD_DATA=/library
USER 10001:10001
EXPOSE 8686
ENTRYPOINT ["/usr/local/bin/rread-server"]
