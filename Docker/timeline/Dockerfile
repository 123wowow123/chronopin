FROM rust:alpine AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM alpine:3
COPY --from=build /app/target/release/timeline-cache /usr/local/bin/
USER 65532:65532
ENTRYPOINT ["timeline-cache"]
