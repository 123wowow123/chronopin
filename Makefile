# On the owner's SD card, run each recipe with the project's local storage guard.
ifneq (,$(findstring /Volumes/SD Card/chronopin/,$(CURDIR)/))
SHELL := /Volumes/SD\ Card/chronopin/with-sd
endif

.PHONY: build test image benchmark benchmark-mixed benchmark-migration check-providers browser smoke check-source
build:
	cargo build --manifest-path native/Cargo.toml --locked --release --bins

test: check-source
	docker build -t chronopin-postgis:17 Docker/postgis
	sh native/tests/isolated.sh
	sh native/jobs/test-suite.sh

image: check-source
	docker build -f native/Dockerfile --build-arg CHRONOPIN_REVISION="$${CHRONOPIN_REVISION:-$$(git rev-parse HEAD 2>/dev/null || true)}" -t chronopin-native:local .
	docker run --rm --network none chronopin-native:local sh -ec 'test -x /usr/local/bin/chronopin && test -x /usr/local/bin/jobs && ! command -v node && ! command -v npm'

browser:
	RUN_BROWSER_BENCH=1 sh native/tests/image.sh
	cargo test --locked --manifest-path native/Cargo.toml --bin chronopin pages_browser:: -- --ignored --nocapture

smoke:
	sh native/tests/image.sh

benchmark-migration:
	sh native/bench/migration.sh

benchmark-mixed:
	sh native/bench/mixed.sh

check-providers:
	cargo test --locked --manifest-path native/Cargo.toml --bin chronopin provider_check_ -- --ignored

benchmark:
	CHRONOPIN_IMAGE="$${CHRONOPIN_IMAGE:-chronopin-native:local}" sh native/bench/run.sh

check-source:
	@files="$$(find . -type d \( -name .git -o -name .scrape -o -name target \) -prune -o \( -name node_modules -o -name .npmrc -o -name .nvmrc -o -name .node-version -o -name npm-shrinkwrap.json -o -name package.json -o -name package-lock.json -o -name pnpm-lock.yaml -o -name yarn.lock -o -name '*.ts' -o -name '*.tsx' -o -name '*.mts' -o -name '*.cts' -o -name '*.cjs' -o \( -name '*.mjs' ! -path './public/jinsei/physics.mjs' \) \) -print)" && \
	test -z "$$files" || { echo "Unexpected Node or TypeScript paths" >&2; echo "$$files" >&2; exit 1; }
	@status=0; grep -rEl --include='*.js' --include='*.mjs' --include='*.sh' \
		"(^#!.*[ /](node|tsx|ts-node)( |$$)|from [\"']node:|require\\([\"']node:)" \
		native/static native/tests native/jobs public scripts || status=$$?; \
	test "$$status" -eq 1 || { echo "Check Node-specific imports and interpreters" >&2; exit 1; }

.PHONY: archive
archive:
	mkdir -p .scrape
	git archive --format=tar.gz --output=.scrape/chronopin-native.tar.gz HEAD \
		native Docker/postgis scripts/db/schema 'src/server/data/*.json' \
		'scripts/industry/*.json' 'scripts/people/data/*.json' public Makefile README.md LICENSE .github/workflows/rust.yml \
		'scripts/boundaries/*.json' 'scripts/construction/*.json' docs/research/three-mile-island-thread-2026-10-24.json docs/research/nuclear-restart-threads-2026-10-24.json 'scripts/products/*.json' 'scripts/restaurants/*.json' 'scripts/music/*.json' \
		'docs/okf/*.md' docs/restaurant-china-guides.json docs/restaurant-san-diego-specials-repair-2026-10-29.json 'scripts/hotels/travel-expansion-*.json' docs/datacenter-stats-research-2026-10-21.json \
		scripts/backup/aphelion.json scripts/backup/equinox.json scripts/backup/perihelion.json \
		scripts/backup/religiousDays.json scripts/backup/solstice.json
