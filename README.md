# Agent Loans Locker

A token vesting and locking program for **Solana** (devnet + mainnet), forked from [Jupiter Locker](https://github.com/jup-ag/jup-lock).
Extended with one USDC loan per vesting lock: an agent locks vesting tokens, posts an offer, a lender fills it in USDC, and repayment or default is enforced on-chain at maturity.

This repository is the contracts-only public mirror: the on-chain program,
its SDK, tests, and tooling. The hosted loan service and board UI that
operate the mainnet deployment are closed-source.

## Program ID

| Network | Address                                        |
| ------- | ---------------------------------------------- |
| Devnet  | `Fvm8Z25vd1Yauj6GB4jsrW7jJyUdNYGeDCWYqcuTtDek` |
| Mainnet | `Fvm8Z25vd1Yauj6GB4jsrW7jJyUdNYGeDCWYqcuTtDek` (deployed 2026-09-26, slot 450694549) |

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
| `clients/`     | Generated Codama client for the program            |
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

**Status: deployed 2026-09-26** (slot 450694549; verifiable-build executable
hash `1cc8d7e93e4ddd05909c8313eb6c7607038413e920b93ad2747b4e5d756d835f`,
proven on-chain by `make verify/local`; upgrade authority is the deploy
wallet `FMMktQmbEQwc8yZnnTWxahy1QY7YhGzRDJnztprJwvZY` pending a multisig
move).

The loan paths (`publish_offer`, `fill`, `settle`, `claim_default`, `close`)
are covered by this repo's own gates — a 68-test e2e over a local validator
and three-tier unit tests — but have **no external audit**. Size early
loans accordingly.

### Deploy

The program id is the same on every cluster; the build's cargo feature pins
the loan currency (canonical USDC on mainnet). Cost (measured at the
2026-09-26 deploy): 4.08 SOL rent-exempt for the 803,400-byte program data
account, plus the compressed IDL account and fees — ~4.2 SOL total.

```bash
make deploy CLUSTER=mainnet    # verifiable build in Docker, then anchor deploy (asks to confirm)
make verify CLUSTER=mainnet    # prove the on-chain build matches this repo
make upgrade CLUSTER=mainnet   # same path, for later upgrades
```

`make test` leaves a **localnet** binary in `target/deploy` — the deploy
targets rebuild with the correct feature pin; never deploy straight from
`target/deploy`. After deploying, update the Program ID table above.

## Audits

The upstream codebases this fork derives from (Jupiter Locker / fogo-locker)
were audited by Codespect, Adevar, OtterSec, and Sec3 before the loan
instructions were added; those reports cover the upstream code only and are
not vendored here. The loan instructions added by this fork have no
external audit (see above).

## Contact

- X: [@frsr_com](https://x.com/frsr_com)
- Security reports: DM [@frsr_com](https://x.com/frsr_com). Please do not
  open public issues for unpatched vulnerabilities.

## License

Apache 2.0
