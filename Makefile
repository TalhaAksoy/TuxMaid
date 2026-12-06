SHELL := /bin/sh
.SHELLFLAGS := -eu -c
.DEFAULT_GOAL := build

CARGO ?= cargo

.PHONY: help build package install uninstall test check run clean

help: ## Show available commands
	@printf "TuxMaid desktop workflow\n\n"
	@grep -E '^[a-zA-Z0-9_-]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*?## "}; {printf "  %-14s %s\n", $$1, $$2}'

build: ## Build the Rust workspace in release mode
	$(CARGO) build --release --workspace

package: ## Stage the FHS tree and the binary archive with checksums
	./scripts/build-linux.sh

install: ## Build and install for the current user into ~/.local
	./install.sh

uninstall: ## Remove the per-user installation
	./uninstall.sh

test: ## Run the complete test suite
	$(CARGO) test --workspace

check: ## Run formatting, Clippy and tests
	$(CARGO) fmt --all -- --check
	$(CARGO) clippy --workspace --all-targets -- -D warnings
	$(CARGO) test --workspace

run: ## Run the desktop application from the build tree
	$(CARGO) run --release -p tuxmaid-gui

clean: ## Remove build artifacts
	$(CARGO) clean
	rm -rf build dist
