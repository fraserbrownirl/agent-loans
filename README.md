# Agent Loans Locker

A token vesting and locking program for **Solana** (devnet + mainnet), forked from [Jupiter Locker](https://github.com/jup-ag/jup-lock).
Extended with one USDC loan per vesting lock: an agent locks vesting tokens, posts an offer, a lender fills it in USDC, and repayment or default is enforced on-chain at maturity.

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
wallet `FMMktQmbEQwc8yZnnTWxahy1QY7YhGzRDJnztprJwvZY` pending the multisig
move after mainnet testing)**, with open findings the operator accepted by
deploying.** Six self-audit rounds are committed under `audits/2026-09-2*`.
The latest (`audits/2026-09-26-claude-fabel-r6/report.md`) verifies every
prior remediation as load-bearing and leaves three findings **open**:

| ID | Severity | What the operator is accepting |
|----|----------|-------------------------------|
| U1 | High | Any uncaught upstream RPC/network error exits the whole service (indexer + crank + API share one process). Observed twice on devnet: an unauthenticated `/estimate` burst tripping RPC 429s, and an `ECONNRESET` during ordinary background operation with no external load. A supervisor that restarts on exit (`systemd Restart=always`, pm2) is **mandatory**, alongside a paid RPC provider. The crank catches up on restart. |
| U2 | Medium | A failed `initializeMint2` sent with `skipPreflight` can pre-date a mint's observed age, lifting the young-token haircut for a premeditated borrower. The estimate is advisory — it labels, it never blocks — so this misprices guidance, it does not move funds. |
| U3 | Low | More than 32 matching PumpSwap pools can evict the deepest honest pool from venue selection. Disclosed in the estimate evidence (`matchCount` vs `poolCount`); the `venue-permissionless` flag already treats pool reserves as counterparty-writable. |

The loan paths (`publish_offer`, `fill`, `settle`, `claim_default`, `close`)
are covered by this repo's own gates — 68-test e2e over a local validator,
three-tier unit tests, six self-audit rounds — but have **no external
audit**. That prototype-vs-audit decision is the operator's, not an
oversight. Size early loans accordingly.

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

### Service (`server/`)

```bash
cd server
RPC_URL=<paid provider — the public endpoint rate-limits the indexer, and under
         estimate load crashes the service (U1)> \
CLUSTER=mainnet \
SERVICE_KEYPAIR=/path/to/service-wallet.json \
PORT=3402 \
npx tsx src/index.ts
```

- Run under a supervisor that restarts on exit — U1 is open (see above).
  A laptop shell is not a host; this needs an always-on machine.
- The service wallet pays rent and fees for `/lock`, the crank's settles and
  claims. ~1 SOL is a comfortable prototype float; watch the balance — the
  crank backs off per-escrow on repeated failure, so a drained wallet
  degrades gracefully but stops settling.
- `STORE_PATH`/`EVENTS_PATH` are per-cluster state. Never reuse a devnet
  file on mainnet: the event backfill cursor is cluster-relative (foreign
  cursors are detected and reset, but a fresh pair of files is the clean
  start).
- `LOAN_MINT` defaults correctly per build pin; do not override it against
  a mismatched binary.
- Estimate load is bounded by `ESTIMATE_CACHE_MAX_ENTRIES` (256) and
  `ESTIMATE_COMPUTE_PER_MIN` (60) in `server/src/config.ts`.

### Board (`web/`)

The page pins program id and cluster at build time and refuses fills against
a mismatched service:

```bash
cd web
VITE_CLUSTER=mainnet \
VITE_RPC_URL=<same paid provider> \
VITE_GENESIS_HASH=5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d \
npm run build
```

The working `web/` tree carries an in-flight UI workstream (uncommitted) —
read `AGENTS.md` before touching or deploying it.

## Audits

The PDFs below cover the upstream codebases this fork derives from (Jupiter Locker / fogo-locker), before the loan instructions were added.

- **Codespect** (2026-02-09): [`audits/058_CODESPECT_IGNITION_FOGO_LOCKER.pdf`](./audits/058_CODESPECT_IGNITION_FOGO_LOCKER.pdf)
- **Adevar** (2026-02-09): [`audits/Adevar_fogo_lock_after_fix_review_report.pdf`](./audits/Adevar_fogo_lock_after_fix_review_report.pdf)
- **OtterSec** (2024-08-15): [`audits/OtterSec_2024_08_15.pdf`](./audits/OtterSec_2024_08_15.pdf)
- **Sec3** (2024-08-05): [`audits/Sec3_2024_08_05.pdf`](./audits/Sec3_2024_08_05.pdf)

The loan instructions added by this fork are covered by six committed
self-audit rounds (`audits/2026-09-2*/report.md`), latest first:
[r6](audits/2026-09-26-claude-fabel-r6/report.md) (three findings open),
[r5](audits/2026-09-26-claude-fabel-r5/report.md),
[r4](audits/2026-09-26-claude-fabel-r4/report.md),
[r3](audits/2026-09-25-claude-fabel-r3/report.md),
[r2](audits/2026-09-25-claude-fabel/report.md),
[r1](audits/2026-09-25-kimi.md).

## Contact

- X: [@frsr_com](https://x.com/frsr_com)
- Security reports: DM [@frsr_com](https://x.com/frsr_com). Please do not
  open public issues for unpatched vulnerabilities — U1/U2/U3 in the r6
  report are already known and documented above.

## License

Apache 2.0
