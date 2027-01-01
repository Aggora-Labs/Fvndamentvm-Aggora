# Shortcuts for contributors. Every target is a plain command you can also run by hand; see docs/contributing/testing.md.
.DEFAULT_GOAL := help
JOBS ?= 4
CARGO_TEST := cargo test --release --locked -j $(JOBS)

.PHONY: help setup check node wallet test-math test-crypto test-wallet test-node test-fuzz test-toolchain

help: ## List the targets
	@grep -hE '^[a-z-]+:.*##' $(MAKEFILE_LIST) | sed -E 's/:.*## /\t/' | expand -t 18

setup: ## Install the git hooks and check the toolchain (missing Go, setup files and monerod are normal at first)
	sh toolchain/install_hooks.sh
	-bash toolchain/check.sh

check: ## Fast checks: links, conflict markers, action pins, reachability guards, commit messages
	python3 toolchain/check_docs.py
	python3 toolchain/check_ci_pins.py
	python3 toolchain/check_reachability.py
	python3 -m unittest toolchain/test_commit_ruling.py

node: ## Build the node, the miner and the signing tools
	cd node && cargo build --release --locked -p agc_node -j $(JOBS)

wallet: ## Build the wallet
	cd wallet && cargo build --release --locked -j $(JOBS)

test-math: ## Test the consensus arithmetic
	cd reference/phase1-math && cargo test --release -j $(JOBS)

test-crypto: ## Test the constants, the hash and the proof verifier
	cd constants && $(CARGO_TEST)
	cd poseidon2 && $(CARGO_TEST)
	cd plonk-verifier && $(CARGO_TEST)

test-wallet: ## Test the wallet, except the tests that make proofs (CI runs those)
	cd wallet && $(CARGO_TEST) --lib
	cd wallet && $(CARGO_TEST) --test city --test term --test value --test wallet --test scan --test no_node_dependency --test submit -- --skip story_21_9_the_two_outputs_in_either_order_and_the_zero_change_of_a_two_input_payment

test-node: ## Test tari_core and agc_node in full (long)
	cd node && $(CARGO_TEST) -p tari_core --lib -- --test-threads=1
	cd node && $(CARGO_TEST) -p agc_node --lib -- --test-threads=1

test-fuzz: ## Replay the fuzz corpus and past crashes
	cd fuzz && $(CARGO_TEST)

test-toolchain: ## Test the repository's own scripts
	python3 -m unittest toolchain/test_commit_ruling.py
	python3 toolchain/test_verify_a_build.py
	python3 toolchain/test_check_reachability.py
	python3 toolchain/check_ci_pins.py --self-test
	bash toolchain/check_assurance_inputs_test.sh
