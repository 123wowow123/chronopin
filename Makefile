.PHONY: build test image benchmark
build:
	cargo build --manifest-path native/Cargo.toml --locked --release --bins

test:
	docker build -t chronopin-postgis:17 Docker/postgis
	sh native/tests/isolated.sh
	sh native/jobs/test.sh
	sh native/jobs/test-entertainment.sh

image:
	docker build -f native/Dockerfile -t chronopin-native:local .
	docker run --rm --network none chronopin-native:local sh -ec 'test -x /usr/local/bin/chronopin && test -x /usr/local/bin/jobs && ! command -v node && ! command -v npm'

benchmark:
	sh native/bench/run.sh

.PHONY: archive
archive:
	mkdir -p .scrape
	git archive --format=tar.gz --output=.scrape/chronopin-native.tar.gz HEAD \
		native Docker/postgis scripts/db/schema 'src/server/data/*.json' \
		'scripts/industry/*.json' 'scripts/people/data/*.json' public Makefile README.md LICENSE \
		'scripts/boundaries/*.json' 'scripts/construction/*.json' docs/research/three-mile-island-thread-2026-10-24.json docs/research/nuclear-restart-threads-2026-10-24.json 'scripts/products/*.json' 'scripts/restaurants/*.json' 'scripts/music/*.json' \
		'docs/okf/*.md' docs/restaurant-china-guides.json docs/datacenter-stats-research-2026-10-21.json \
		scripts/backup/aphelion.json scripts/backup/equinox.json scripts/backup/perihelion.json \
		scripts/backup/religiousDays.json scripts/backup/solstice.json
