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

## Audits

The PDFs below cover the upstream codebases this fork derives from (Jupiter Locker / fogo-locker), before the loan instructions were added.

- **Codespect** (2026-02-09): [`audits/058_CODESPECT_IGNITION_FOGO_LOCKER.pdf`](./audits/058_CODESPECT_IGNITION_FOGO_LOCKER.pdf)
- **Adevar** (2026-02-09): [`audits/Adevar_fogo_lock_after_fix_review_report.pdf`](./audits/Adevar_fogo_lock_after_fix_review_report.pdf)
- **OtterSec** (2024-08-15): [`audits/OtterSec_2024_08_15.pdf`](./audits/OtterSec_2024_08_15.pdf)
- **Sec3** (2024-08-05): [`audits/Sec3_2024_08_05.pdf`](./audits/Sec3_2024_08_05.pdf)

## License

Apache 2.0
