# Многостадийная сборка `cyclo-serve`: Rust собирает, в рантайме только бинарь.
# Контекст — корень репозитория: `docker build -t cyclo-serve:local .`
FROM rust:1.98-slim-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked -p cyclorithm-serve

FROM debian:bookworm-slim
RUN useradd --create-home --shell /usr/sbin/nologin cyclo
COPY --from=build /src/target/release/cyclo-serve /usr/local/bin/cyclo-serve
USER cyclo
ENV CYCLO_PORT=8080
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
  CMD ["/usr/local/bin/cyclo-serve", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/cyclo-serve"]
