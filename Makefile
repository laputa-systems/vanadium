.POSIX:
.PHONY: help build test check lint sources sources-reset next status brief run web contracts qualify-web show unit claim land

# Every checkout grades the engine it built, whatever build directory the host shares.
export CARGO_TARGET_DIR = target
export VANADIUM_REVISION := $(shell git rev-parse --short=12 HEAD)

CARGO = cargo
CLIMB = target/debug/climb

help:
	@echo 'Workers:     make brief U=UNIT | run T=SELECTOR | web T=PATH | contracts | show C=CASE | unit U=UNIT'
	@echo 'Coordinator: make next | status | qualify-web | claim U=UNIT L=LANE | land U=UNIT'
	@echo 'Project:     make sources | sources-reset | build | test | lint | check'

build:
	$(CARGO) build -q

test:
	$(CARGO) test -q
	$(MAKE) build

sources:
	sh scripts/sources.sh

sources-reset:
	sh scripts/sources.sh --reset

lint:
	CARGO_BUILD_WARNINGS=deny $(CARGO) check -q --all-targets
	shellcheck --shell=sh --enable=check-extra-masked-returns scripts/*.sh tools/climb/tests/*.sh

check: lint test
	$(CLIMB) check
	VANADIUM_SHELL_DIR="$(CURDIR)/target/debug" $(CARGO) test -q -p shell-interrupt --test commands -- --include-ignored

next status: build
	@$(CLIMB) $@

brief: build
	@$(CLIMB) brief '$(U)'

run: build
	@$(CLIMB) run $(T)

web contracts qualify-web: build
	@$(CLIMB) $@ $(T)

show: build
	@$(CLIMB) show '$(C)'

unit: lint test
	@$(CLIMB) unit '$(U)'

claim: build
	@sh scripts/hill.sh claim '$(U)' '$(L)'

land:
	@sh scripts/hill.sh land '$(U)'
