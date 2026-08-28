# Build a static musl binary, then ship it on a bare Alpine (~12 MB total).
FROM rust:1.97-alpine AS build
RUN apk add --no-cache build-base
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release -p vela-currency-server && strip target/release/vela-currency

FROM alpine:3.22
RUN adduser -D -u 10001 vela && mkdir -p /data && chown vela /data
COPY --from=build /src/target/release/vela-currency /usr/local/bin/vela-currency
USER vela
ENV SNAPSHOT_PATH=/data/snapshot.json
EXPOSE 8080
VOLUME /data
# busybox wget ships with alpine — used by the compose healthcheck.
HEALTHCHECK --interval=60s --timeout=5s --start-period=15s \
  CMD wget -qO- http://127.0.0.1:8080/health || exit 1
CMD ["vela-currency"]
