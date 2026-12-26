.POSIX:
.PHONY: help build test check lint sources sources-reset next status brief run show unit claim land

CLIMB = target/debug/climb

help:
	@echo 'Workers:     make brief U=UNIT | run T=SELECTOR | show C=CASE | unit U=UNIT'
	@echo 'Coordinator: make next | status | claim U=UNIT L=LANE | land U=UNIT'
	@echo 'Project:     make sources | sources-reset | build | test | lint | check'

build:
	cargo build -q

test:
	cargo test -q

sources:
	sh scripts/sources.sh

sources-reset:
	sh scripts/sources.sh --reset

lint:
	cargo clippy -q --all-targets -- -D warnings
	shellcheck --shell=sh --enable=check-extra-masked-returns scripts/*.sh tools/climb/tests/engine.sh

check: build lint test
	$(CLIMB) check

next status: build
	@$(CLIMB) $@

brief: build
	@$(CLIMB) brief '$(U)'

run: build
	@$(CLIMB) run $(T)

show: build
	@$(CLIMB) show '$(C)'

unit: build test
	@$(CLIMB) unit '$(U)'

claim: build
	@sh scripts/hill.sh claim '$(U)' '$(L)'

land:
	@sh scripts/hill.sh land '$(U)'
