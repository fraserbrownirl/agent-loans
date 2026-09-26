# Locker (fork of fogo-locker with one USDC loan per vesting lock)

# One program id for every cluster. The program keypair is a local secret
# at keys/locker-keypair.json (gitignored, never committed); mainnet gets a
# fresh offline keypair and a Squads multisig upgrade authority.
PROGRAM_ID_localnet := Fvm8Z25vd1Yauj6GB4jsrW7jJyUdNYGeDCWYqcuTtDek
PROGRAM_ID_devnet   := Fvm8Z25vd1Yauj6GB4jsrW7jJyUdNYGeDCWYqcuTtDek
PROGRAM_ID_mainnet  := Fvm8Z25vd1Yauj6GB4jsrW7jJyUdNYGeDCWYqcuTtDek

PROGRAM_SO := target/deploy/locker.so
SOLANA_VERSION := 2.1.21
DOCKER_IMAGE := solanafoundation/solana-verifiable-build:$(SOLANA_VERSION)

# TODO: set once this fork is published; solana-verify verify-from-repo needs
# a public remote.
REPO_URL := https://github.com/REPLACE-WHEN-PUBLISHED/agent_loans

CLUSTER ?= devnet
RPC_localnet := http://localhost:8899
RPC_devnet   := https://api.devnet.solana.com
RPC_mainnet  := https://api.mainnet-beta.solana.com

# Cluster → cargo feature for the loan-mint pin (programs/locker/src/util/
# token2022.rs). Deploy paths name their feature set explicitly; never rely
# on `default` — a feature-less build pins the devnet test mint, on mainnet
# too, and would reject every canonical-USDC loan.
FEATURE_localnet := localnet
FEATURE_devnet   :=
FEATURE_mainnet  := mainnet

PROGRAM_KEYPAIR := keys/locker-keypair.json
PROGRAM_ID  := $(PROGRAM_ID_$(CLUSTER))

# Deploy wallet (payer, and upgrade authority until the multisig move).
# Name it explicitly: anchor prefers Anchor.toml's provider.wallet over
# ANCHOR_WALLET, so an env var alone silently deploys from the wrong key.
WALLET ?= .keys/authority.json

.DEFAULT_GOAL := help

# Build

build: ## Build on-chain program (CLUSTER=localnet|devnet|mainnet)
	$(MAKE) build/$(CLUSTER)

build/localnet: ## Build for localnet (any classic-SPL loan mint)
	anchor build -p locker -- --features localnet

build/devnet: ## Build for Solana devnet (loan mint pinned to the devnet test mint)
	anchor build -p locker
	@cp target/idl/locker.json ./sdk/artifacts/

build/mainnet: ## Build for Solana mainnet (loan mint pinned to canonical USDC)
	anchor build -p locker -- --features mainnet
	@cp target/idl/locker.json ./sdk/artifacts/

build/verifiable: ## Build verifiable binary in Docker (feature-pinned per CLUSTER)
	solana-verify build --library-name locker --base-image $(DOCKER_IMAGE) $(if $(FEATURE_$(CLUSTER)),-- --features $(FEATURE_$(CLUSTER)))

# Test

# The gate owns the validator lifecycle and calls the test script
# directly: `anchor test` exits 1 on teardown ("os error 2") even when
# every test passes — an always-red gate trains people to judge by
# eyeball. Run ts-mocha with the two env vars anchor would set; the exit
# code is the suite's, i.e. truthful. The validator's --bpf-program set
# mirrors the [[test.genesis]] entries in Anchor.toml. The validator is
# killed by PID, never pkill — a developer's own validator on the same
# machine is not this gate's to kill.
TEST_VALIDATOR := solana-test-validator --reset --quiet \
	--bpf-program $(PROGRAM_ID_localnet) target/deploy/locker.so \
	--bpf-program EBZDYx7599krFc4m2govwBdZcicr4GgepqC78m71nsHS artifacts/transfer_hook_counter.so
TEST_VALIDATOR_PID := /tmp/locker-test-validator.pid

test: build/localnet ## Run all tests (anchor suite + service e2e + freshness + server units)
	@if [ -f $(TEST_VALIDATOR_PID) ]; then kill $$(cat $(TEST_VALIDATOR_PID)) 2>/dev/null; rm -f $(TEST_VALIDATOR_PID); sleep 1; fi
	@$(TEST_VALIDATOR) > /tmp/locker-test-validator.log 2>&1 & echo $$! > $(TEST_VALIDATOR_PID); \
	 for i in $$(seq 1 30); do \
	   solana airdrop 100 $$(solana address -k .keys/authority.json) --url http://127.0.0.1:8899 >/dev/null 2>&1 && break; \
	   sleep 1; \
	 done; \
	 ANCHOR_PROVIDER_URL=http://127.0.0.1:8899 ANCHOR_WALLET=.keys/authority.json \
	 NO_DNA=1 npm run test:ts; \
	 status=$$?; \
	 if [ $$status -eq 0 ]; then cd server && npx tsx test/e2e.ts || status=$$?; cd ..; fi; \
	 kill $$(cat $(TEST_VALIDATOR_PID)) 2>/dev/null; rm -f $(TEST_VALIDATOR_PID); \
	 if [ $$status -eq 0 ]; then $(MAKE) test/freshness || status=$$?; fi; \
	 if [ $$status -eq 0 ]; then $(MAKE) test/server || status=$$?; fi; \
	 exit $$status

test/unit: ## Run unit tests only (localnet + default + mainnet pin configs)
	cargo test --features localnet
	cargo test -p locker
	cargo test -p locker --features mainnet

test/server: ## Server unit tests (events cursor, decode guard, batch ceiling, loans metrics, estimator) + test lint
	cd server && npx tsx test/events.test.ts
	cd server && npx tsx test/decode-guard.test.ts
	cd server && npx tsx test/batch.test.ts
	cd server && npx tsx test/loans.test.ts
	cd server && npx tsx test/estimate.test.ts
	cd server && npx tsx test/reader-fixtures.test.ts
	cd server && npx tsx test/scheduler.test.ts
	cd server && npx tsx test/rate-limit.test.ts
	cd server && node test/src-coverage.mjs
	cd server && node test/endpoint-coverage.mjs
	cd server && npx eslint test/

# The committed SDK artifacts must match a fresh regeneration, so a stale
# artifact can never ship green. The IDL is feature-independent (verified
# by audit 2026-09-25-claude-fabel), so the localnet build's IDL is a valid
# reference. Codama regenerates into the working tree; a content-hash
# before/after comparison fails the gate when that changes anything.
test/freshness: ## Fail if committed IDL / Codama client differ from regeneration
	@test -f target/idl/locker.json || { echo "no target/idl/locker.json — run a build first"; exit 1; }
	@cmp -s target/idl/locker.json sdk/artifacts/locker.json || { echo "sdk/artifacts/locker.json is stale — run: cp target/idl/locker.json sdk/artifacts/"; exit 1; }
	@before=$$(find clients/ts/locker/src/generated -type f | sort | xargs shasum | shasum | awk '{print $$1}'); \
	 npx codama run js >/dev/null 2>&1; \
	 after=$$(find clients/ts/locker/src/generated -type f | sort | xargs shasum | shasum | awk '{print $$1}'); \
	 if [ "$$before" != "$$after" ]; then echo "Codama client is stale — run: npx codama run js and commit"; exit 1; fi
	@echo "freshness: IDL and Codama client match regeneration"

# Code Quality

fmt: ## Format Rust code
	cargo fmt --all

fmt/check: ## Check Rust formatting
	cargo fmt --all --check

lint: ## Run clippy
	cargo clippy --all-targets -- -D warnings

audit: ## Run security audit
	cargo audit

# Deploy

deploy: _check-cluster _check-program-keypair ## Deploy program (CLUSTER=localnet|devnet|mainnet)
ifeq ($(CLUSTER),mainnet)
	@printf "\033[31mDeploy to MAINNET? [y/N] \033[0m" && read ans && [ $${ans:-N} = y ]
endif
	$(MAKE) build/verifiable
	anchor deploy -p locker --provider.cluster $(RPC_$(CLUSTER)) --provider.wallet $(WALLET) --program-keypair $(PROGRAM_KEYPAIR)

upgrade: _check-cluster _check-program-keypair ## Upgrade program (CLUSTER=localnet|devnet|mainnet)
ifeq ($(CLUSTER),mainnet)
	@printf "\033[31mUpgrade on MAINNET? [y/N] \033[0m" && read ans && [ $${ans:-N} = y ]
endif
	$(MAKE) build/verifiable
	@# anchor 0.32's `upgrade` takes `--program-id`, not `-p`; `deploy` with
	@# the program keypair IS an in-place upgrade when the program exists.
	anchor deploy -p locker --provider.cluster $(RPC_$(CLUSTER)) --provider.wallet $(WALLET) --program-keypair $(PROGRAM_KEYPAIR)

# Verify

hash: ## Print executable hash of built program
	@solana-verify get-executable-hash $(PROGRAM_SO)

verify: _check-cluster ## Verify on-chain program matches repo
	solana-verify verify-from-repo \
		--url $(RPC_$(CLUSTER)) \
		--program-id $(PROGRAM_ID) \
		--library-name locker \
		--base-image $(DOCKER_IMAGE) \
		$(REPO_URL)

verify/local: _check-cluster ## Verify on-chain bytes match the local build (no public repo needed)
	@local=$$(solana-verify get-executable-hash $(PROGRAM_SO)); \
	 chain=$$(solana-verify --url $(RPC_$(CLUSTER)) get-program-hash $(PROGRAM_ID)); \
	 echo "local:   $$local"; echo "onchain: $$chain"; \
	 [ "$$local" = "$$chain" ] && echo "verify/local: match" || { echo "verify/local: MISMATCH"; exit 1; }

# Utilities

help: ## Show this help
	@awk 'BEGIN {FS = ":.*?## "} /^[a-zA-Z\/_-]+:.*?## / {printf "  \033[32m%-15s\033[0m %s\n", $$1, $$2}' $(MAKEFILE_LIST)

clean: ## Remove build artifacts
	cargo clean
	rm -rf target/deploy

size: build ## Show program size
	@ls -lh $(PROGRAM_SO) | awk '{printf "Program size: %s\n", $$5}'

show: _check-cluster ## Show program info on cluster
	@solana program show $(PROGRAM_ID) --url $(RPC_$(CLUSTER)) 2>/dev/null || echo "Program not deployed on $(CLUSTER)"

_check-cluster:
	@test -n "$(RPC_$(CLUSTER))" || (echo "Error: Invalid CLUSTER '$(CLUSTER)'" && exit 1)

_check-program-keypair:
	@test -f $(PROGRAM_KEYPAIR) || (echo "Error: Program keypair not found at $(PROGRAM_KEYPAIR)" && exit 1)
