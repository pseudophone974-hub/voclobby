# Image du serveur relais (utilisée par Render)
FROM rust:1-slim AS build
WORKDIR /app
COPY . .
RUN cargo build --release -p lobby-server

FROM debian:stable-slim
COPY --from=build /app/target/release/lobby-server /usr/local/bin/lobby-server
CMD ["lobby-server"]
