FROM rust:1.101-alpine AS builder
RUN apk add --no-cache musl-dev
WORKDIR /work
COPY native/Cargo.toml native/Cargo.lock ./
COPY native/src src
COPY native/static static
COPY native/sql sql
COPY native/tests tests
RUN cargo test --locked --release --bins && cargo build --locked --release --bins

FROM alpine:3
RUN apk add --no-cache ca-certificates postgresql17-client
WORKDIR /srv
COPY --from=builder /work/target/release/chronopin /usr/local/bin/
COPY --from=builder /work/target/release/jobs /usr/local/bin/
COPY scripts/db/schema/ scripts/db/schema/
COPY scripts/industry/*.json scripts/industry/
COPY public/ public/
COPY scripts/people/data/*.json scripts/people/data/
COPY src/server/data/*.json src/server/data/
ENV CHRONOPIN_ROOT=/srv BIND=0.0.0.0:3080
USER 65532:65532
EXPOSE 3080
CMD ["chronopin"]
