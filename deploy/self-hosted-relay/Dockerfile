# The open-source relay server of the same release line as Bloop (iroh 1.7),
# built from its published source with its own lock file. Nothing of Bloop is in it.
FROM rust:1.91-bookworm AS build
RUN cargo install iroh-relay --version 1.7.0 --locked --features server --root /out

FROM debian:bookworm-slim
# curl is for the health check only.
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /out/bin/iroh-relay /usr/local/bin/iroh-relay
COPY start.sh health.sh /usr/local/bin/
CMD ["sh", "/usr/local/bin/start.sh"]
