FROM rust:1.101-alpine AS builder
RUN apk add --no-cache musl-dev
WORKDIR /work
COPY native/Cargo.toml native/Cargo.lock ./
COPY native/src src
COPY native/static static
COPY native/sql sql
COPY native/tests tests
ARG CHRONOPIN_REVISION
RUN printf '%s\n' "$CHRONOPIN_REVISION" > /work/revision
RUN cargo test --locked --release --bins && cargo build --locked --release --bins

FROM alpine:3
RUN apk add --no-cache ca-certificates postgresql17-client poppler-utils pango-tools font-noto font-noto-cjk font-noto-arabic font-noto-devanagari font-noto-thai
WORKDIR /srv
COPY --from=builder /work/target/release/chronopin /usr/local/bin/
COPY --from=builder /work/target/release/jobs /usr/local/bin/
COPY --from=builder /work/revision /srv/revision
COPY scripts/db/schema/ scripts/db/schema/
COPY scripts/boundaries/research-pin-wikis-2026-10-25.json scripts/boundaries/us-redraw-sources-2026-10-25.json scripts/boundaries/
COPY scripts/construction/*.json scripts/construction/
COPY docs/research/three-mile-island-thread-2026-10-24.json docs/research/nuclear-restart-threads-2026-10-24.json docs/research/
COPY scripts/hotels/travel-expansion-*.json scripts/hotels/
COPY scripts/industry/*.json scripts/industry/
COPY scripts/products/blurbs.json scripts/products/carPerf.json scripts/products/taste.json scripts/products/
COPY scripts/restaurants/diningRubric.json scripts/restaurants/mediaBackfill.json scripts/restaurants/menuItemReviews.json scripts/restaurants/
COPY scripts/music/*.json scripts/music/
COPY scripts/music/stats/*.json scripts/music/stats/
COPY docs/okf/ docs/okf/
COPY docs/restaurant-san-diego-specials-repair-2026-10-29.json docs/restaurant-china-guides.json docs/datacenter-stats-research-2026-10-21.json docs/
COPY scripts/backup/aphelion.json scripts/backup/equinox.json scripts/backup/perihelion.json scripts/backup/religiousDays.json scripts/backup/solstice.json scripts/backup/
COPY public/ public/
COPY scripts/people/data/*.json scripts/people/data/
COPY src/server/data/*.json src/server/data/
ENV CHRONOPIN_ROOT=/srv BIND=0.0.0.0:3080
USER 65532:65532
EXPOSE 3080
CMD ["chronopin"]
