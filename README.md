# Agent Loans Locker

A token vesting and locking program for **Solana** (devnet + mainnet), forked from [Jupiter Locker](https://github.com/jup-ag/jup-lock).
Extended with one USDC loan per vesting lock: an agent locks vesting tokens, posts an offer, a lender fills it in USDC, and repayment or default is enforced on-chain at maturity.

## Program ID

| Network | Address                                        |
| ------- | ---------------------------------------------- |
| Devnet  | `Fvm8Z25vd1Yauj6GB4jsrW7jJyUdNYGeDCWYqcuTtDek` |
| Mainnet | `Fvm8Z25vd1Yauj6GB4jsrW7jJyUdNYGeDCWYqcuTtDek` (not yet deployed) |

## Quick Start

```bash
# Build the program
make build

# Run tests
make test

# See all commands
make help
```

## Components

| Directory      | Description                                       |
| -------------- | ------------------------------------------------- |
| `programs/`    | On-chain Anchor program (Rust)                    |
| `cli/`         | Command-line interface for escrow operations       |
| `sdk/`         | TypeScript SDK and IDL artifacts                   |
| `merkle-tree/` | Merkle tree library for batch escrow creation      |
| `tests/`       | Integration tests (TypeScript/Mocha)               |

## Development

```bash
# Format code
make fmt

# Run linter
make lint

# Unit tests only
make test/unit

# Deploy to Solana devnet
make deploy CLUSTER=devnet
```

## Mainnet

The program id is the same on every cluster; the build's cargo feature pins
the loan currency (canonical USDC on mainnet). Deploy and upgrade both go
through the confirm-gated Makefile targets:

```bash
make deploy CLUSTER=mainnet    # verifiable build, then anchor deploy (asks to confirm)
make upgrade CLUSTER=mainnet   # same, for later upgrades
make verify CLUSTER=mainnet    # prove the on-chain build matches this repo
```

Service (`server/`) on mainnet:

```bash
cd server
RPC_URL=<a real RPC provider — the public endpoint rate-limits the indexer> \
CLUSTER=mainnet \
SERVICE_KEYPAIR=/path/to/service-wallet.json \
PORT=3402 \
npx tsx src/index.ts
```

- The service wallet pays rent and fees for `/lock`, the crank's settles and
  claims. Fund it and watch the balance; the crank backs off per-escrow on
  repeated failure, so a drained wallet degrades gracefully but stops
  settling.
- `STORE_PATH`/`EVENTS_PATH` are per-cluster state. Never reuse a devnet
  file on mainnet: the event backfill cursor is cluster-relative (foreign
  cursors are detected and reset, but a fresh pair of files is the clean
  start).
- `LOAN_MINT` defaults correctly per build pin; do not override it against
  a mismatched binary.

**Risk call.** The audits below cover the upstream vesting code before the
loan instructions were added. The loan paths (`publish_offer`, `fill`,
`settle`, `claim_default`, `close`) are covered by this repo's own gates —
68-test e2e over a local validator, three-tier unit tests, and four
self-audits (`audits/2026-09-2*`) — but have no external audit. That is a
deliberate prototype-vs-audit decision for the operator, not an oversight.

## Audits

The PDFs below cover the upstream codebases this fork derives from (Jupiter Locker / fogo-locker), before the loan instructions were added.

- **Codespect** (2026-02-09): [`audits/058_CODESPECT_IGNITION_FOGO_LOCKER.pdf`](./audits/058_CODESPECT_IGNITION_FOGO_LOCKER.pdf)
- **Adevar** (2026-02-09): [`audits/Adevar_fogo_lock_after_fix_review_report.pdf`](./audits/Adevar_fogo_lock_after_fix_review_report.pdf)
- **OtterSec** (2024-08-15): [`audits/OtterSec_2024_08_15.pdf`](./audits/OtterSec_2024_08_15.pdf)
- **Sec3** (2024-08-05): [`audits/Sec3_2024_08_05.pdf`](./audits/Sec3_2024_08_05.pdf)

## License

Apache 2.0
