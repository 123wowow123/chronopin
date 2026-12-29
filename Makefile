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
