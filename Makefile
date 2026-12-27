.POSIX:
.PHONY: help build test test-cargo test-nextest check check-heap lint sources sources-reset next status brief run web contracts qualify-web show unit claim land

# Every checkout grades the engine it built, whatever build directory the host shares.
export CARGO_TARGET_DIR = target
export VANADIUM_REVISION := $(shell git rev-parse --short=12 HEAD)

CARGO = cargo
PAGE_RUNNER = cargo
CLIMB = target/debug/climb

help:
	@echo 'Workers:     make brief U=UNIT | run T=SELECTOR | web T=PATH | contracts | show C=CASE | unit U=UNIT'
	@echo 'Coordinator: make next | status | qualify-web | claim U=UNIT L=LANE | land U=UNIT'
	@echo 'Project:     make sources | sources-reset | build | test | lint | check'

build:
	$(CARGO) build -q

test: test-$(PAGE_RUNNER)
	$(MAKE) build

test-cargo:
	$(CARGO) test -q

test-nextest:
	$(CARGO) test -q --workspace --exclude web-page
	$(CARGO) test -q -p web-page --doc
	$(CARGO) nextest run -p web-page --profile default --ignore-default-filter --no-tests fail --retries 0 \
		--test-threads "$${CPU_SLOT_COUNT:?run under agent-admit and cpu-slot}" --status-level fail

sources:
	sh scripts/sources.sh

sources-reset:
	sh scripts/sources.sh --reset

lint:
	CARGO_BUILD_WARNINGS=deny $(CARGO) check -q --all-targets
	shellcheck --shell=sh --enable=check-extra-masked-returns scripts/*.sh tools/climb/tests/*.sh

check-heap:
	@set -eu; tree=$$(git rev-parse --verify HEAD:crates/js-heap); \
		changes=$$(git status --porcelain=v1 --untracked-files=all -- crates/js-heap); \
		test "$$tree" = 2b9636edf6e8340ed999fa7eb9c2eaad4ddfd59b && test -z "$$changes" || \
		{ echo 'js-heap differs from the pending independent review at 9501d68' >&2; exit 1; }

check: check-heap lint test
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
