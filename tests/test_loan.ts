import * as anchor from "@coral-xyz/anchor";
import { BN, Wallet, web3 } from "@coral-xyz/anchor";
import {
  ASSOCIATED_TOKEN_PROGRAM_ID,
  createAssociatedTokenAccountIdempotent,
  createAssociatedTokenAccountInstruction,
  createInitializeMint2Instruction,
  createInitializePermanentDelegateInstruction,
  createMint,
  ExtensionType,
  getAccount,
  getAssociatedTokenAddressSync,
  getMintLen,
  mintTo,
  TOKEN_2022_PROGRAM_ID,
  TOKEN_PROGRAM_ID,
  createTransferCheckedInstruction,
} from "@solana/spl-token";
import { sha256 } from "js-sha256";
import { assert } from "chai";
import { createAndFundWallet, sleep } from "./common";
import { closeVestingEscrow, createLockerProgram } from "./locker_utils";
import {
  sendAndConfirmTransaction,
  SystemProgram,
  Transaction,
} from "@solana/web3.js";

const provider = anchor.AnchorProvider.env();
provider.opts.commitment = "confirmed";

const PROGRAM_ID = new web3.PublicKey(
  "Fvm8Z25vd1Yauj6GB4jsrW7jJyUdNYGeDCWYqcuTtDek"
);

function u64(n: number | BN): Buffer {
  return Buffer.from(new BN(n).toArray("le", 8));
}

/// Hard offer bounds fixed at open_lock and committed in the schedule hash.
interface OfferBounds {
  maxPrincipal: BN;
  minTermSecs: BN;
  maxFeeBps: BN;
}

/// Fits every offer the suite publishes: 1_000_000 principal, 1_100_000
/// repay (exactly 1000 bps), 10-day terms.
const DEFAULT_BOUNDS: OfferBounds = {
  maxPrincipal: new BN(1_000_000),
  minTermSecs: new BN(1),
  maxFeeBps: new BN(1_000),
};

function scheduleHash(
  recipient: web3.PublicKey,
  mint: web3.PublicKey,
  start: BN,
  cliff: BN,
  frequency: BN,
  cliffAmount: BN,
  perPeriod: BN,
  periods: BN,
  authority: web3.PublicKey,
  bounds: OfferBounds
): Buffer {
  const bytes = Buffer.concat([
    recipient.toBuffer(),
    mint.toBuffer(),
    u64(start),
    u64(cliff),
    u64(frequency),
    u64(cliffAmount),
    u64(perPeriod),
    u64(periods),
    authority.toBuffer(),
    u64(bounds.maxPrincipal),
    u64(bounds.minTermSecs),
    u64(bounds.maxFeeBps),
  ]);
  return Buffer.from(sha256.array(bytes));
}

describe("loan", () => {
  const program = createLockerProgram();
  let payer: web3.Keypair;
  let recipient: web3.Keypair;
  let lender: web3.Keypair;
  let mint: web3.PublicKey;
  let mintAuthority: web3.Keypair;
  let recipientToken: web3.PublicKey;
  // Loan currency: a plain 6-decimal classic-SPL mint as a USDC stand-in.
  // Localnet builds accept any classic mint; pinned builds take USDC only.
  let loanMint: web3.PublicKey;
  let lenderLoanToken: web3.PublicKey;
  let recipientLoanToken: web3.PublicKey;

  const escrowLoanToken = (escrow: web3.PublicKey) =>
    getAssociatedTokenAddressSync(loanMint, escrow, true);

  /// Repay by a plain token transfer to the escrow's loan ATA — the same
  /// shape as an agent's wallet_transfer in production.
  async function repay(escrow: web3.PublicKey, amount: number) {
    const tx = new Transaction().add(
      createTransferCheckedInstruction(
        recipientLoanToken,
        loanMint,
        escrowLoanToken(escrow),
        recipient.publicKey,
        BigInt(amount),
        6
      )
    );
    await sendAndConfirmTransaction(provider.connection, tx, [recipient]);
  }

  const cliffAmount = new BN(200_000);
  const perPeriod = new BN(100_000);
  const periods = new BN(10);
  const total = cliffAmount.add(perPeriod.mul(periods));

  before(async () => {
    payer = (await createAndFundWallet(provider.connection)).keypair;
    recipient = (await createAndFundWallet(provider.connection)).keypair;
    lender = (await createAndFundWallet(provider.connection)).keypair;
    mintAuthority = web3.Keypair.generate();
    const mintKey = web3.Keypair.generate();
    mint = mintKey.publicKey;

    const lamports = await provider.connection.getMinimumBalanceForRentExemption(82);
    const tx = new Transaction().add(
      SystemProgram.createAccount({
        fromPubkey: payer.publicKey,
        newAccountPubkey: mint,
        space: 82,
        lamports,
        programId: TOKEN_PROGRAM_ID,
      }),
      createInitializeMint2Instruction(mint, 6, mintAuthority.publicKey, null, TOKEN_PROGRAM_ID)
    );
    await sendAndConfirmTransaction(provider.connection, tx, [payer, mintKey]);
    recipientToken = await createAssociatedTokenAccountIdempotent(
      provider.connection,
      payer,
      mint,
      recipient.publicKey
    );
    await mintTo(
      provider.connection,
      payer,
      mint,
      recipientToken,
      mintAuthority,
      BigInt(total.add(new BN(5)).toString())
    );

    loanMint = await createMint(
      provider.connection,
      payer,
      mintAuthority.publicKey,
      null,
      6,
      undefined,
      undefined,
      TOKEN_PROGRAM_ID
    );
    lenderLoanToken = await createAssociatedTokenAccountIdempotent(
      provider.connection,
      payer,
      loanMint,
      lender.publicKey
    );
    await mintTo(
      provider.connection,
      payer,
      loanMint,
      lenderLoanToken,
      mintAuthority,
      BigInt(20_000_000)
    );
    // The recipient's loan ATA is created by the first fill
    // (init_if_needed), mirroring an agent that never held the loan mint.
    recipientLoanToken = getAssociatedTokenAddressSync(loanMint, recipient.publicKey);
  });

  it("funds with excess refunded, lends USDC, and returns to idle when repaid", async () => {
    const now = Math.floor(Date.now() / 1000);
    const start = new BN(now);
    const cliff = new BN(now + 40 * 24 * 60 * 60);
    const frequency = new BN(24 * 60 * 60);
    const authority = recipient.publicKey;
    const hash = scheduleHash(
      recipient.publicKey,
      mint,
      start,
      cliff,
      frequency,
      cliffAmount,
      perPeriod,
      periods,
      authority,
      DEFAULT_BOUNDS
    );
    const [base] = web3.PublicKey.findProgramAddressSync(
      [Buffer.from("base"), recipient.publicKey.toBuffer(), mint.toBuffer(), hash],
      PROGRAM_ID
    );
    const [escrow] = web3.PublicKey.findProgramAddressSync(
      [Buffer.from("escrow"), base.toBuffer()],
      PROGRAM_ID
    );
    const escrowToken = getAssociatedTokenAddressSync(mint, escrow, true);

    await program.methods
      .openLock({
        vestingStartTime: start,
        cliffTime: cliff,
        frequency,
        cliffUnlockAmount: cliffAmount,
        amountPerPeriod: perPeriod,
        numberOfPeriod: periods,
        offerAuthority: authority,
        ...DEFAULT_BOUNDS,
      })
      .accounts({
        payer: payer.publicKey,
        base,
        escrow,
        tokenMint: mint,
        escrowToken,
        recipient: recipient.publicKey,
        loanMint,
        escrowLoanToken: escrowLoanToken(escrow),
        loanTokenProgram: TOKEN_PROGRAM_ID,
        tokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([payer])
      .rpc();

    const extra = 5;
    await mintTo(
      provider.connection,
      payer,
      mint,
      escrowToken,
      mintAuthority,
      BigInt(total.addn(extra).toString())
    );

    const before = await getAccount(provider.connection, recipientToken);
    await program.methods
      .confirmLock()
      .accounts({
        escrow,
        tokenMint: mint,
        escrowToken,
        recipient: recipient.publicKey,
        recipientToken,
        tokenProgram: TOKEN_PROGRAM_ID,
      })
      .rpc();
    const after = await getAccount(provider.connection, recipientToken);
    assert.equal(Number(after.amount - before.amount), extra);

    const vault = await getAccount(provider.connection, escrowToken);
    assert.equal(vault.amount.toString(), total.toString());

    try {
      await program.methods
        .cancelUnfunded()
        .accounts({
          escrow,
          tokenMint: mint,
          escrowToken,
          recipient: recipient.publicKey,
          recipientToken,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .signers([recipient])
        .rpc();
      assert.fail("idle lock must not cancel");
    } catch (err) {
      assert.include(String(err), "WrongLoanState");
    }

    const expiry = new BN(now + 60);
    const maturity = new BN(now + 10 * 24 * 60 * 60);
    await program.methods
      .publishOffer({
        principal: new BN(1_000_000),
        repayAmount: new BN(1_100_000),
        maturity,
        offerExpiry: expiry,
      })
      .accounts({
        escrow,
        offerAuthority: recipient.publicKey,
      })
      .signers([recipient])
      .rpc();

    const stray = 25_000;
    await sendAndConfirmTransaction(
      provider.connection,
      new Transaction().add(
        SystemProgram.transfer({
          fromPubkey: lender.publicKey,
          toPubkey: escrow,
          lamports: stray,
        })
      ),
      [lender]
    );

    // Stray lamports are swept to the recipient while the offer is live.
    const recipientBeforeSweep = await provider.connection.getBalance(recipient.publicKey);
    await program.methods
      .sweep()
      .accounts({
        escrow,
        payer: payer.publicKey,
        recipient: recipient.publicKey,
        loanMint,
        escrowLoanToken: escrowLoanToken(escrow),
        recipientLoanToken,
        loanTokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([payer])
      .rpc();
    const recipientAfterSweep = await provider.connection.getBalance(recipient.publicKey);
    assert.equal(recipientAfterSweep - recipientBeforeSweep, stray);

    const lenderBeforeFill = (await getAccount(provider.connection, lenderLoanToken)).amount;
    await program.methods
      .fill(new BN(1))
      .accounts({
        escrow,
        lender: lender.publicKey,
        recipient: recipient.publicKey,
        loanMint,
        lenderLoanToken,
        recipientLoanToken,
        loanTokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([lender])
      .rpc();

    const lenderAfterFill = (await getAccount(provider.connection, lenderLoanToken)).amount;
    assert.equal((lenderBeforeFill - lenderAfterFill).toString(), "1000000");
    // The principal landed in the recipient's loan ATA (created by the
    // sweep above; fill would have created it otherwise).
    const recipientLoanAccount = await getAccount(provider.connection, recipientLoanToken);
    assert.equal(recipientLoanAccount.amount.toString(), "1000000");

    try {
      await program.methods
        .fill(new BN(1))
        .accounts({
          escrow,
          lender: lender.publicKey,
          recipient: recipient.publicKey,
          loanMint,
          lenderLoanToken,
          recipientLoanToken,
          loanTokenProgram: TOKEN_PROGRAM_ID,
          associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
        })
        .signers([lender])
        .rpc();
      assert.fail("second fill must fail");
    } catch (err) {
      assert.include(String(err), "WrongLoanState");
    }

    // Repay 1_100_000 + 7 overpayment: top up the 100_007 the principal
    // does not cover, then a plain token transfer to the escrow loan ATA.
    await mintTo(
      provider.connection,
      payer,
      loanMint,
      recipientLoanToken,
      mintAuthority,
      BigInt(100_007)
    );
    await repay(escrow, 1_100_000 + 7);

    const lenderBefore = (await getAccount(provider.connection, lenderLoanToken)).amount;
    await program.methods
      .settle()
      .accounts({
        escrow,
        payer: payer.publicKey,
        lender: lender.publicKey,
        recipient: recipient.publicKey,
        loanMint,
        escrowLoanToken: escrowLoanToken(escrow),
        lenderLoanToken,
        recipientLoanToken,
        loanTokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([payer])
      .rpc();
    const lenderAfter = (await getAccount(provider.connection, lenderLoanToken)).amount;
    assert.equal((lenderAfter - lenderBefore).toString(), "1100000");
    // The 7-unit overpayment returns to the recipient.
    const recipientAfterSettle = (await getAccount(provider.connection, recipientLoanToken)).amount;
    assert.equal(recipientAfterSettle.toString(), "7");

    const state = await program.account.vestingEscrow.fetch(escrow);
    assert.equal(state.loanState, 0);
  });

  const DAY = 24 * 60 * 60;

  interface LockCtx {
    base: web3.PublicKey;
    escrow: web3.PublicKey;
    escrowToken: web3.PublicKey;
  }

  // Schedule uniqueness comes from a monotonic counter, never the clock
  // (audit R5: now + salt collided whenever the elapsed time between two
  // tests equalled their salt difference — 2 of 3 clean runs went red on a
  // good product). Every base is now + seq*1000; 1000s exceeds both any
  // salt (<=20) and any realistic elapsed time between two open_lock calls,
  // so no two schedules in a run can share a PDA. All bases stay < 1 day in
  // the future, i.e. pre-first-vesting-period, matching prior semantics.
  let scheduleSeq = 0;
  function nextScheduleBase(): number {
    return Math.floor(Date.now() / 1000) + ++scheduleSeq * 1000;
  }

  // salt shifts the schedule within a test's window; the counter base keeps
  // tests apart. fixedStart pins the schedule so a test can re-open the
  // exact same lock. extraSigners sign alongside the payer (e.g. the
  // recipient, required when open_lock attaches a vault that already holds
  // a balance — R2).
  async function openLockWith(
    mintKey: web3.PublicKey,
    tokenProgram: web3.PublicKey,
    salt: number,
    bounds: OfferBounds = DEFAULT_BOUNDS,
    loan: { mint: web3.PublicKey; program: web3.PublicKey } | null = null,
    fixedStart: number | null = null,
    extraSigners: web3.Keypair[] = []
  ): Promise<LockCtx> {
    const loanMintKey = loan?.mint ?? loanMint;
    const loanProgram = loan?.program ?? TOKEN_PROGRAM_ID;
    const now = fixedStart ?? nextScheduleBase();
    const start = new BN(now + salt);
    const cliff = new BN(now + salt + 40 * DAY);
    const authority = recipient.publicKey;
    const hash = scheduleHash(
      recipient.publicKey,
      mintKey,
      start,
      cliff,
      new BN(DAY),
      cliffAmount,
      perPeriod,
      periods,
      authority,
      bounds
    );
    const [base] = web3.PublicKey.findProgramAddressSync(
      [Buffer.from("base"), recipient.publicKey.toBuffer(), mintKey.toBuffer(), hash],
      PROGRAM_ID
    );
    const [escrow] = web3.PublicKey.findProgramAddressSync(
      [Buffer.from("escrow"), base.toBuffer()],
      PROGRAM_ID
    );
    const escrowToken = getAssociatedTokenAddressSync(mintKey, escrow, true, tokenProgram);

    const ix = await program.methods
      .openLock({
        vestingStartTime: start,
        cliffTime: cliff,
        frequency: new BN(DAY),
        cliffUnlockAmount: cliffAmount,
        amountPerPeriod: perPeriod,
        numberOfPeriod: periods,
        offerAuthority: authority,
        ...bounds,
      })
      .accounts({
        payer: payer.publicKey,
        base,
        escrow,
        tokenMint: mintKey,
        escrowToken,
        recipient: recipient.publicKey,
        loanMint: loanMintKey,
        escrowLoanToken: getAssociatedTokenAddressSync(loanMintKey, escrow, true, loanProgram),
        loanTokenProgram: loanProgram,
        tokenProgram,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .instruction();
    // The IDL marks recipient signer:false (the common path needs no
    // signature); a conditional signer (R2: recipient signs when the vault
    // already holds funds) is flipped into the message's signer set here —
    // anchor-ts's .signers() alone cannot sign for an account the IDL does
    // not mark as a signer.
    for (const key of ix.keys) {
      if (extraSigners.some((s) => s.publicKey.equals(key.pubkey))) key.isSigner = true;
    }
    await sendAndConfirmTransaction(
      provider.connection,
      new Transaction().add(ix),
      [payer, ...extraSigners]
    );
    return { base, escrow, escrowToken };
  }

  async function fundAndConfirm(
    lock: LockCtx,
    mintKey: web3.PublicKey,
    tokenProgram: web3.PublicKey,
    recipToken: web3.PublicKey
  ) {
    await mintTo(
      provider.connection,
      payer,
      mintKey,
      lock.escrowToken,
      mintAuthority,
      BigInt(total.toString()),
      [],
      undefined,
      tokenProgram
    );
    await program.methods
      .confirmLock()
      .accounts({
        escrow: lock.escrow,
        tokenMint: mintKey,
        escrowToken: lock.escrowToken,
        recipient: recipient.publicKey,
        recipientToken: recipToken,
        tokenProgram,
      })
      .rpc();
  }

  async function publishDefault(
    escrow: web3.PublicKey,
    opts: { expiry?: BN; maturity?: BN } = {}
  ) {
    const now = Math.floor(Date.now() / 1000);
    await program.methods
      .publishOffer({
        principal: new BN(1_000_000),
        repayAmount: new BN(1_100_000),
        maturity: opts.maturity ?? new BN(now + 10 * DAY),
        offerExpiry: opts.expiry ?? new BN(now + 60),
      })
      .accounts({ escrow, offerAuthority: recipient.publicKey })
      .signers([recipient])
      .rpc();
  }

  async function fill(escrow: web3.PublicKey, nonce: number) {
    await program.methods
      .fill(new BN(nonce))
      .accounts({
        escrow,
        lender: lender.publicKey,
        recipient: recipient.publicKey,
        loanMint,
        lenderLoanToken,
        recipientLoanToken,
        loanTokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([lender])
      .rpc();
  }

  async function settle(escrow: web3.PublicKey) {
    await program.methods
      .settle()
      .accounts({
        escrow,
        payer: payer.publicKey,
        lender: lender.publicKey,
        recipient: recipient.publicKey,
        loanMint,
        escrowLoanToken: escrowLoanToken(escrow),
        lenderLoanToken,
        recipientLoanToken,
        loanTokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([payer])
      .rpc();
  }

  async function claimDefault(
    lock: LockCtx,
    mintKey: web3.PublicKey,
    tokenProgram: web3.PublicKey,
    lenderKey: web3.Keypair,
    lenderToken: web3.PublicKey
  ) {
    await program.methods
      .claimDefault()
      .accounts({
        escrow: lock.escrow,
        tokenMint: mintKey,
        escrowToken: lock.escrowToken,
        lender: lenderKey.publicKey,
        lenderToken,
        recipient: recipient.publicKey,
        loanMint,
        escrowLoanToken: escrowLoanToken(lock.escrow),
        // Derived from the passed key so the non-lender case reaches the
        // NotLender constraint instead of failing token-owner first.
        lenderLoanToken: getAssociatedTokenAddressSync(loanMint, lenderKey.publicKey),
        recipientLoanToken,
        loanTokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
        tokenProgram,
      })
      .signers([lenderKey])
      .rpc();
  }

  it("rejects a settle that moves nothing", async () => {
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 21);
    await fundAndConfirm(lock, mint, TOKEN_PROGRAM_ID, recipientToken);
    await publishDefault(lock.escrow, {});
    await fill(lock.escrow, 1);
    // Active with an empty loan ATA: a settle moves zero and must fail —
    // a permissionless no-op that emitted EventSettled{amount: 0} was an
    // attacker-writable payment count downstream (audit r4 S2).
    try {
      await settle(lock.escrow);
      assert.fail("expected AmountIsZero");
    } catch (err) {
      assert.include(String(err), "AmountIsZero");
    }
  });

  it("enforces the offer bounds fixed at open_lock", async () => {
    const tight: OfferBounds = {
      maxPrincipal: new BN(500_000),
      minTermSecs: new BN(5 * DAY),
      maxFeeBps: new BN(500),
    };
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 20, tight);
    await fundAndConfirm(lock, mint, TOKEN_PROGRAM_ID, recipientToken);

    const now = Math.floor(Date.now() / 1000);
    // Within every bound: 400k principal, 250 bps fee, 10-day term.
    const terms = {
      principal: new BN(400_000),
      repayAmount: new BN(410_000),
      maturity: new BN(now + 10 * DAY),
      offerExpiry: new BN(now + 60),
    };
    const attempt = (over: Partial<typeof terms>) =>
      program.methods
        .publishOffer({ ...terms, ...over })
        .accounts({ escrow: lock.escrow, offerAuthority: recipient.publicKey })
        .signers([recipient])
        .rpc();
    const expectReject = async (p: Promise<string>, why: string) => {
      try {
        await p;
        assert.fail(`expected InvalidOfferTerms: ${why}`);
      } catch (err) {
        assert.include(String(err), "InvalidOfferTerms", why);
      }
    };

    await expectReject(attempt({ principal: new BN(500_001) }), "principal above the cap");
    await expectReject(
      attempt({ maturity: new BN(now + 5 * DAY - 60) }),
      "term below the minimum"
    );
    // 24_000 fee on 400_000 principal is 600 bps, above the 500 bps cap.
    await expectReject(attempt({ repayAmount: new BN(424_000) }), "fee above the cap");

    await attempt({});
    const s = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal((s as any).loanState, 1); // Offered

    // The bounds are committed in the schedule hash: changing any bound
    // moves the escrow address, so a front-runner cannot open the same
    // lock with weaker bounds.
    const h1 = scheduleHash(
      recipient.publicKey, mint, new BN(now), new BN(now + 40 * DAY), new BN(DAY),
      cliffAmount, perPeriod, periods, recipient.publicKey, tight
    );
    const h2 = scheduleHash(
      recipient.publicKey, mint, new BN(now), new BN(now + 40 * DAY), new BN(DAY),
      cliffAmount, perPeriod, periods, recipient.publicKey,
      { ...tight, maxFeeBps: new BN(10_000) }
    );
    assert.notEqual(h1.toString("hex"), h2.toString("hex"));
  });

  it("returns vault tokens to the recipient on cancel while unfunded", async () => {
    const fixedStart = nextScheduleBase();
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 1, DEFAULT_BOUNDS, null, fixedStart);
    await mintTo(
      provider.connection,
      payer,
      mint,
      lock.escrowToken,
      mintAuthority,
      BigInt(123_456)
    );

    const before = await getAccount(provider.connection, recipientToken);
    await program.methods
      .cancelUnfunded()
      .accounts({
        escrow: lock.escrow,
        tokenMint: mint,
        escrowToken: lock.escrowToken,
        recipient: recipient.publicKey,
        recipientToken,
        loanMint,
        escrowLoanToken: escrowLoanToken(lock.escrow),
        loanTokenProgram: TOKEN_PROGRAM_ID,
        tokenProgram: TOKEN_PROGRAM_ID,
      })
      .signers([recipient])
      .rpc();
    const after = await getAccount(provider.connection, recipientToken);
    assert.equal(Number(after.amount - before.amount), 123_456);
    // Terminal paths leave ZERO program-owned accounts behind: escrow,
    // collateral vault ATA, and loan ATA are all gone (their rent went to
    // the recipient). An orphaned vault ATA would strand its rent and
    // brick the schedule — the re-open below is the regression test.
    assert.isNull(await provider.connection.getAccountInfo(lock.escrow));
    assert.isNull(await provider.connection.getAccountInfo(lock.escrowToken));
    assert.isNull(await provider.connection.getAccountInfo(escrowLoanToken(lock.escrow)));

    const reopened = await openLockWith(mint, TOKEN_PROGRAM_ID, 1, DEFAULT_BOUNDS, null, fixedStart);
    assert.equal(reopened.escrow.toBase58(), lock.escrow.toBase58());
  });

  it("cancel_unfunded rejects anyone but the recipient", async () => {
    const fixedStart = nextScheduleBase();
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 1, DEFAULT_BOUNDS, null, fixedStart);
    const stranger = (await createAndFundWallet(provider.connection)).keypair;

    // Naming the real recipient but signing as a stranger: the recipient's
    // signature is required, so the transaction never reaches the program.
    try {
      await program.methods
        .cancelUnfunded()
        .accounts({
          escrow: lock.escrow,
          tokenMint: mint,
          escrowToken: lock.escrowToken,
          recipient: recipient.publicKey,
          recipientToken,
          loanMint,
          escrowLoanToken: escrowLoanToken(lock.escrow),
          loanTokenProgram: TOKEN_PROGRAM_ID,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .signers([stranger])
        .rpc();
      assert.fail("cancel without the recipient's signature must fail");
    } catch (err) {
      // anchor-ts preflight: "unknown signer"; the runtime: "signature
      // verification failure". Both prove the recipient must sign.
      assert.match(String(err).toLowerCase(), /signer|signature/);
    }

    // Signing as a stranger and naming themselves recipient: has_one.
    const strangerToken = await createAssociatedTokenAccountIdempotent(
      provider.connection,
      payer,
      mint,
      stranger.publicKey
    );
    try {
      await program.methods
        .cancelUnfunded()
        .accounts({
          escrow: lock.escrow,
          tokenMint: mint,
          escrowToken: lock.escrowToken,
          recipient: stranger.publicKey,
          recipientToken: strangerToken,
          loanMint,
          escrowLoanToken: escrowLoanToken(lock.escrow),
          loanTokenProgram: TOKEN_PROGRAM_ID,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .signers([stranger])
        .rpc();
      assert.fail("cancel naming a stranger as recipient must fail");
    } catch (err) {
      assert.include(String(err), "ConstraintHasOne");
    }

    // The lock is untouched: still on-chain, still Unfunded.
    const s = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal((s as any).loanState, 4); // Unfunded
  });

  it("recovers funding that lands after a cancel when the schedule re-opens", async () => {
    const fixedStart = nextScheduleBase();
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 1, DEFAULT_BOUNDS, null, fixedStart);

    // The recipient cancels their own unfunded lock (signed — N1).
    await program.methods
      .cancelUnfunded()
      .accounts({
        escrow: lock.escrow,
        tokenMint: mint,
        escrowToken: lock.escrowToken,
        recipient: recipient.publicKey,
        recipientToken,
        loanMint,
        escrowLoanToken: escrowLoanToken(lock.escrow),
        loanTokenProgram: TOKEN_PROGRAM_ID,
        tokenProgram: TOKEN_PROGRAM_ID,
      })
      .signers([recipient])
      .rpc();
    assert.isNull(await provider.connection.getAccountInfo(lock.escrow));
    assert.isNull(await provider.connection.getAccountInfo(lock.escrowToken));

    // A funding transfer already in flight lands AFTER the cancel — the
    // wallet creates the vault ATA for the closed escrow PDA and deposits
    // the full collateral, exactly as /prepare instructs wallet tools.
    await sendAndConfirmTransaction(
      provider.connection,
      new Transaction().add(
        createAssociatedTokenAccountInstruction(
          payer.publicKey,
          lock.escrowToken,
          lock.escrow,
          mint
        )
      ),
      [payer]
    );
    await mintTo(
      provider.connection,
      payer,
      mint,
      lock.escrowToken,
      mintAuthority,
      BigInt(total.toString())
    );

    // Re-opening the identical schedule re-attaches the orphaned vault:
    // the re-created escrow PDA is its authority, so the balance becomes
    // this lock's collateral. Pre-N1-fix this open_lock failed at init and
    // the deposit was stranded under a dead PDA. The vault already holds
    // funds, so binding them needs the recipient's signature (R2).
    const reopened = await openLockWith(mint, TOKEN_PROGRAM_ID, 1, DEFAULT_BOUNDS, null, fixedStart, [recipient]);
    assert.equal(reopened.escrow.toBase58(), lock.escrow.toBase58());
    const vault = await getAccount(provider.connection, lock.escrowToken);
    assert.equal(vault.amount.toString(), total.toString());

    // The lock confirms — the late funding is recovered as collateral.
    await program.methods
      .confirmLock()
      .accounts({
        escrow: lock.escrow,
        tokenMint: mint,
        escrowToken: lock.escrowToken,
        recipient: recipient.publicKey,
        recipientToken,
        tokenProgram: TOKEN_PROGRAM_ID,
      })
      .rpc();
    const s = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal((s as any).loanState, 0); // Idle
  });

  it("rejects a stranger re-opening a cancelled schedule over a late deposit", async () => {
    // Audit R2, case F: the recipient cancels; their in-flight funding
    // lands into the dead PDA's ATA; a stranger re-opens the identical
    // schedule (paying the rent, becoming creator) and the crank confirms —
    // the recipient's withdrawn tokens are re-locked for the full term.
    // Binding a pre-existing balance now needs the recipient's signature.
    const fixedStart = nextScheduleBase();
    const salt = 1;
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, salt, DEFAULT_BOUNDS, null, fixedStart);

    await program.methods
      .cancelUnfunded()
      .accounts({
        escrow: lock.escrow,
        tokenMint: mint,
        escrowToken: lock.escrowToken,
        recipient: recipient.publicKey,
        recipientToken,
        loanMint,
        escrowLoanToken: escrowLoanToken(lock.escrow),
        loanTokenProgram: TOKEN_PROGRAM_ID,
        tokenProgram: TOKEN_PROGRAM_ID,
      })
      .signers([recipient])
      .rpc();
    assert.isNull(await provider.connection.getAccountInfo(lock.escrow));

    // The late deposit lands, re-creating the orphaned vault ATA.
    await sendAndConfirmTransaction(
      provider.connection,
      new Transaction().add(
        createAssociatedTokenAccountInstruction(
          payer.publicKey,
          lock.escrowToken,
          lock.escrow,
          mint
        )
      ),
      [payer]
    );
    await mintTo(
      provider.connection,
      payer,
      mint,
      lock.escrowToken,
      mintAuthority,
      BigInt(total.toString())
    );

    // The stranger derives the (public) schedule and re-opens it, paying
    // their own rent. Same params as the original open, so the same PDA.
    const stranger = (await createAndFundWallet(provider.connection)).keypair;
    const start = new BN(fixedStart + salt);
    const cliff = new BN(fixedStart + salt + 40 * DAY);
    const hash = scheduleHash(
      recipient.publicKey, mint, start, cliff, new BN(DAY),
      cliffAmount, perPeriod, periods, recipient.publicKey, DEFAULT_BOUNDS
    );
    const [base] = web3.PublicKey.findProgramAddressSync(
      [Buffer.from("base"), recipient.publicKey.toBuffer(), mint.toBuffer(), hash],
      PROGRAM_ID
    );
    const [escrow] = web3.PublicKey.findProgramAddressSync(
      [Buffer.from("escrow"), base.toBuffer()],
      PROGRAM_ID
    );
    assert.equal(escrow.toBase58(), lock.escrow.toBase58());
    try {
      await program.methods
        .openLock({
          vestingStartTime: start,
          cliffTime: cliff,
          frequency: new BN(DAY),
          cliffUnlockAmount: cliffAmount,
          amountPerPeriod: perPeriod,
          numberOfPeriod: periods,
          offerAuthority: recipient.publicKey,
          ...DEFAULT_BOUNDS,
        })
        .accounts({
          payer: stranger.publicKey,
          base,
          escrow,
          tokenMint: mint,
          escrowToken: lock.escrowToken,
          recipient: recipient.publicKey,
          loanMint,
          escrowLoanToken: escrowLoanToken(escrow),
          loanTokenProgram: TOKEN_PROGRAM_ID,
          tokenProgram: TOKEN_PROGRAM_ID,
          associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
        })
        .signers([stranger])
        .rpc();
      assert.fail("stranger re-open over a funded orphan vault must fail");
    } catch (err) {
      assert.include(String(err), "MissingRecipientSignature");
    }
    // The schedule is still dead: the stranger's re-open left nothing.
    assert.isNull(await provider.connection.getAccountInfo(lock.escrow));

    // The recipient can still re-open and recover the deposit themselves.
    const reopened = await openLockWith(mint, TOKEN_PROGRAM_ID, salt, DEFAULT_BOUNDS, null, fixedStart, [recipient]);
    assert.equal(reopened.escrow.toBase58(), lock.escrow.toBase58());
    const vault = await getAccount(provider.connection, lock.escrowToken);
    assert.equal(vault.amount.toString(), total.toString());
  });

  it("opens a lock whose vault and loan ATAs were pre-created", async () => {
    // A griefer derives the schedule from public /prepare output and
    // creates both ATAs BEFORE open_lock. Pre-fix the vault init failed
    // and the schedule was bricked; init_if_needed makes the pre-created
    // accounts attach instead.
    const fixedStart = nextScheduleBase();
    const salt = 7;
    const start = new BN(fixedStart + salt);
    const cliff = new BN(fixedStart + salt + 40 * DAY);
    const hash = scheduleHash(
      recipient.publicKey, mint, start, cliff, new BN(DAY),
      cliffAmount, perPeriod, periods, recipient.publicKey, DEFAULT_BOUNDS
    );
    const [base] = web3.PublicKey.findProgramAddressSync(
      [Buffer.from("base"), recipient.publicKey.toBuffer(), mint.toBuffer(), hash],
      PROGRAM_ID
    );
    const [escrow] = web3.PublicKey.findProgramAddressSync(
      [Buffer.from("escrow"), base.toBuffer()],
      PROGRAM_ID
    );
    const vault = getAssociatedTokenAddressSync(mint, escrow, true);
    const loanAta = getAssociatedTokenAddressSync(loanMint, escrow, true);
    await sendAndConfirmTransaction(
      provider.connection,
      new Transaction().add(
        createAssociatedTokenAccountInstruction(payer.publicKey, vault, escrow, mint),
        createAssociatedTokenAccountInstruction(payer.publicKey, loanAta, escrow, loanMint)
      ),
      [payer]
    );

    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, salt, DEFAULT_BOUNDS, null, fixedStart);
    assert.equal(lock.escrow.toBase58(), escrow.toBase58());
    const s = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal((s as any).loanState, 4); // Unfunded
  });

  it("rejects a stale fill nonce and bumps the nonce on re-publish", async () => {
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 2);
    await fundAndConfirm(lock, mint, TOKEN_PROGRAM_ID, recipientToken);
    await publishDefault(lock.escrow);

    try {
      await fill(lock.escrow, 2);
      assert.fail("stale nonce must fail");
    } catch (err) {
      assert.include(String(err), "NonceMismatch");
    }

    await program.methods
      .withdrawOffer()
      .accounts({ escrow: lock.escrow, offerAuthority: recipient.publicKey })
      .signers([recipient])
      .rpc();
    await publishDefault(lock.escrow);

    try {
      await fill(lock.escrow, 1);
      assert.fail("nonce from a withdrawn offer must fail");
    } catch (err) {
      assert.include(String(err), "NonceMismatch");
    }

    await fill(lock.escrow, 2);
    const state = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal(state.loanState, 2);
  });

  it("rejects fill after offer expiry and allows re-publish once expired", async () => {
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 3);
    await fundAndConfirm(lock, mint, TOKEN_PROGRAM_ID, recipientToken);
    const now = Math.floor(Date.now() / 1000);
    await publishDefault(lock.escrow, { expiry: new BN(now + 3) });

    try {
      await publishDefault(lock.escrow);
      assert.fail("re-publish over a live offer must fail");
    } catch (err) {
      assert.include(String(err), "WrongLoanState");
    }

    await sleep(4_000);
    try {
      await fill(lock.escrow, 1);
      assert.fail("expired offer must not fill");
    } catch (err) {
      assert.include(String(err), "OfferExpired");
    }

    await publishDefault(lock.escrow);
    await fill(lock.escrow, 2);
    const state = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal(state.loanState, 2);
  });

  it("rejects publish and withdraw from a non-authority signer", async () => {
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 4);
    await fundAndConfirm(lock, mint, TOKEN_PROGRAM_ID, recipientToken);

    const now = Math.floor(Date.now() / 1000);
    try {
      await program.methods
        .publishOffer({
          principal: new BN(1_000_000),
          repayAmount: new BN(1_100_000),
          maturity: new BN(now + 10 * DAY),
          offerExpiry: new BN(now + 60),
        })
        .accounts({ escrow: lock.escrow, offerAuthority: lender.publicKey })
        .signers([lender])
        .rpc();
      assert.fail("non-authority publish must fail");
    } catch (err) {
      assert.include(String(err), "NotPermitToDoThisAction");
    }

    await publishDefault(lock.escrow);
    try {
      await program.methods
        .withdrawOffer()
        .accounts({ escrow: lock.escrow, offerAuthority: lender.publicKey })
        .signers([lender])
        .rpc();
      assert.fail("non-authority withdraw must fail");
    } catch (err) {
      assert.include(String(err), "NotPermitToDoThisAction");
    }

    await program.methods
      .withdrawOffer()
      .accounts({ escrow: lock.escrow, offerAuthority: recipient.publicKey })
      .signers([recipient])
      .rpc();
    const state = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal(state.loanState, 0);
  });

  it("rejects claim_default before maturity and seizes everything after it", async () => {
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 5);
    await fundAndConfirm(lock, mint, TOKEN_PROGRAM_ID, recipientToken);
    const now = Math.floor(Date.now() / 1000);
    await publishDefault(lock.escrow, { expiry: new BN(now + 3), maturity: new BN(now + 4) });
    await fill(lock.escrow, 1);

    const lenderToken = await createAssociatedTokenAccountIdempotent(
      provider.connection,
      payer,
      mint,
      lender.publicKey
    );

    try {
      await claimDefault(lock, mint, TOKEN_PROGRAM_ID, lender, lenderToken);
      assert.fail("not delinquent yet");
    } catch (err) {
      assert.include(String(err), "NotDelinquent");
    }

    try {
      await claimDefault(lock, mint, TOKEN_PROGRAM_ID, recipient, recipientToken);
      assert.fail("non-lender must not default the loan");
    } catch (err) {
      assert.include(String(err), "NotLender");
    }

    await sleep(5_500);
    await claimDefault(lock, mint, TOKEN_PROGRAM_ID, lender, lenderToken);

    const lenderAccount = await getAccount(provider.connection, lenderToken);
    assert.equal(lenderAccount.amount.toString(), total.toString());
    const state = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal(state.loanState, 3);
    assert.equal(state.seizedAmount.toString(), total.toString());
  });

  it("claim_default creates the lender's collateral ATA when missing", async () => {
    // A lender who never held the collateral token has no ATA for it;
    // recovering from a default must not fail on that.
    const lender2 = (await createAndFundWallet(provider.connection)).keypair;
    const lender2LoanToken = await createAssociatedTokenAccountIdempotent(
      provider.connection,
      payer,
      loanMint,
      lender2.publicKey
    );
    await mintTo(
      provider.connection,
      payer,
      loanMint,
      lender2LoanToken,
      mintAuthority,
      BigInt(1_000_000)
    );

    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 11);
    await fundAndConfirm(lock, mint, TOKEN_PROGRAM_ID, recipientToken);
    const now = Math.floor(Date.now() / 1000);
    await publishDefault(lock.escrow, { expiry: new BN(now + 3), maturity: new BN(now + 4) });
    await program.methods
      .fill(new BN(1))
      .accounts({
        escrow: lock.escrow,
        lender: lender2.publicKey,
        recipient: recipient.publicKey,
        loanMint,
        lenderLoanToken: lender2LoanToken,
        recipientLoanToken,
        loanTokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([lender2])
      .rpc();

    const lender2Token = getAssociatedTokenAddressSync(mint, lender2.publicKey);
    assert.isNull(await provider.connection.getAccountInfo(lender2Token));

    await sleep(5_500);
    await claimDefault(lock, mint, TOKEN_PROGRAM_ID, lender2, lender2Token);

    const acct = await getAccount(provider.connection, lender2Token);
    assert.equal(acct.amount.toString(), total.toString());
    const state = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal(state.loanState, 3);
  });

  it("refuses to close while active and closes a defaulted lock once seized", async () => {
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 7);
    await fundAndConfirm(lock, mint, TOKEN_PROGRAM_ID, recipientToken);
    const now = Math.floor(Date.now() / 1000);
    await publishDefault(lock.escrow, { expiry: new BN(now + 3), maturity: new BN(now + 4) });
    await fill(lock.escrow, 1);

    // The creator token account must exist before close is attempted, or
    // account validation fails before the state gate runs.
    await createAssociatedTokenAccountIdempotent(
      provider.connection,
      payer,
      mint,
      payer.publicKey
    );

    // Active: the close path is gated by loan state.
    try {
      await closeVestingEscrow({
        isAssertion: false,
        escrow: lock.escrow,
        creator: payer,
      });
      assert.fail("active loan must not close");
    } catch (err) {
      assert.include(String(err), "WrongLoanState");
    }

    await sleep(5_500);
    const lenderToken = await createAssociatedTokenAccountIdempotent(
      provider.connection,
      payer,
      mint,
      lender.publicKey
    );
    await claimDefault(lock, mint, TOKEN_PROGRAM_ID, lender, lenderToken);
    const state = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal(state.loanState, 3);
    assert.equal(state.seizedAmount.toString(), total.toString());

    // Defaulted with everything seized: claimed == total - seized == 0, so
    // the lock is terminal and closes.
    await closeVestingEscrow({
      isAssertion: true,
      escrow: lock.escrow,
      creator: payer,
    });
  });

  it("settles a partial repayment then seizes the exact proportional remainder", async () => {
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 6);
    await fundAndConfirm(lock, mint, TOKEN_PROGRAM_ID, recipientToken);
    // Half repaid; delinquency comes from the short maturity alone.
    const now = Math.floor(Date.now() / 1000);
    await publishDefault(lock.escrow, {
      expiry: new BN(now + 5),
      maturity: new BN(now + 8),
    });
    await fill(lock.escrow, 1);

    await repay(lock.escrow, 550_000);

    const lenderBefore = (await getAccount(provider.connection, lenderLoanToken)).amount;
    await settle(lock.escrow);
    const lenderAfter = (await getAccount(provider.connection, lenderLoanToken)).amount;
    assert.equal((lenderAfter - lenderBefore).toString(), "550000");

    let state = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal(state.loanState, 2);
    assert.equal(state.repaid.toString(), "550000");

    await sleep(9_500);
    const lenderToken = await createAssociatedTokenAccountIdempotent(
      provider.connection,
      payer,
      mint,
      lender.publicKey
    );
    const tokensBefore = (await getAccount(provider.connection, lenderToken)).amount;
    await claimDefault(lock, mint, TOKEN_PROGRAM_ID, lender, lenderToken);

    // floor(1_200_000 * (1_100_000 - 550_000) / 1_100_000) = 600_000 exactly
    const tokensAfter = (await getAccount(provider.connection, lenderToken)).amount;
    assert.equal((tokensAfter - tokensBefore).toString(), "600000");
    state = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal(state.loanState, 3);
    assert.equal(state.seizedAmount.toString(), "600000");
  });

  it("pays an unsettled repayment and seizes collateral in one claim_default", async () => {
    const lock = await openLockWith(mint, TOKEN_PROGRAM_ID, 10);
    await fundAndConfirm(lock, mint, TOKEN_PROGRAM_ID, recipientToken);
    const now = Math.floor(Date.now() / 1000);
    await publishDefault(lock.escrow, {
      expiry: new BN(now + 5),
      maturity: new BN(now + 8),
    });
    await fill(lock.escrow, 1);

    // Repay half, but let claim_default run the settle itself.
    await repay(lock.escrow, 550_000);

    await sleep(9_500);
    const lenderToken = await createAssociatedTokenAccountIdempotent(
      provider.connection,
      payer,
      mint,
      lender.publicKey
    );
    const lenderBefore = (await getAccount(provider.connection, lenderLoanToken)).amount;
    const tokensBefore = (await getAccount(provider.connection, lenderToken)).amount;
    await claimDefault(lock, mint, TOKEN_PROGRAM_ID, lender, lenderToken);
    const lenderAfter = (await getAccount(provider.connection, lenderLoanToken)).amount;

    // Repayment tokens and seized collateral land in one instruction.
    assert.equal((lenderAfter - lenderBefore).toString(), "550000");
    const tokensAfter = (await getAccount(provider.connection, lenderToken)).amount;
    assert.equal((tokensAfter - tokensBefore).toString(), "600000");
    const state = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal(state.loanState, 3);
    assert.equal(state.repaid.toString(), "550000");
    assert.equal(state.seizedAmount.toString(), "600000");
  });

  it("supports a token-2022 loan lock end to end", async () => {
    const mint2022 = await createMint(
      provider.connection,
      payer,
      mintAuthority.publicKey,
      null,
      6,
      web3.Keypair.generate(),
      undefined,
      TOKEN_2022_PROGRAM_ID
    );
    const lock = await openLockWith(mint2022, TOKEN_2022_PROGRAM_ID, 7);
    const recipientToken2022 = await createAssociatedTokenAccountIdempotent(
      provider.connection,
      payer,
      mint2022,
      recipient.publicKey,
      {},
      TOKEN_2022_PROGRAM_ID
    );
    await fundAndConfirm(lock, mint2022, TOKEN_2022_PROGRAM_ID, recipientToken2022);
    await publishDefault(lock.escrow);

    // The collateral is Token-2022; the loan legs stay classic SPL.
    const recipientBefore = (await getAccount(provider.connection, recipientLoanToken)).amount;
    await fill(lock.escrow, 1);
    const recipientAfter = (await getAccount(provider.connection, recipientLoanToken)).amount;
    assert.equal((recipientAfter - recipientBefore).toString(), "1000000");

    await mintTo(
      provider.connection,
      payer,
      loanMint,
      recipientLoanToken,
      mintAuthority,
      BigInt(100_000)
    );
    await repay(lock.escrow, 1_100_000);
    const lenderBefore = (await getAccount(provider.connection, lenderLoanToken)).amount;
    await settle(lock.escrow);
    const lenderAfter = (await getAccount(provider.connection, lenderLoanToken)).amount;
    assert.equal((lenderAfter - lenderBefore).toString(), "1100000");

    const state = await program.account.vestingEscrow.fetch(lock.escrow);
    assert.equal(state.loanState, 0);
    assert.equal(state.tokenProgramFlag, 1);
  });

  it("rejects mints with a permanent delegate or a freeze authority", async () => {
    const delegateMint = web3.Keypair.generate();
    const mintLen = getMintLen([ExtensionType.PermanentDelegate]);
    const lamports = await provider.connection.getMinimumBalanceForRentExemption(mintLen);
    await sendAndConfirmTransaction(
      provider.connection,
      new Transaction().add(
        SystemProgram.createAccount({
          fromPubkey: payer.publicKey,
          newAccountPubkey: delegateMint.publicKey,
          space: mintLen,
          lamports,
          programId: TOKEN_2022_PROGRAM_ID,
        }),
        createInitializePermanentDelegateInstruction(
          delegateMint.publicKey,
          payer.publicKey,
          TOKEN_2022_PROGRAM_ID
        ),
        createInitializeMint2Instruction(
          delegateMint.publicKey,
          6,
          mintAuthority.publicKey,
          null,
          TOKEN_2022_PROGRAM_ID
        )
      ),
      [payer, delegateMint]
    );

    try {
      await openLockWith(delegateMint.publicKey, TOKEN_2022_PROGRAM_ID, 8);
      assert.fail("permanent delegate mint must be rejected");
    } catch (err) {
      assert.include(String(err), "UnsupportedMintExtension");
    }

    const freezeMint = web3.Keypair.generate();
    const freezeLamports = await provider.connection.getMinimumBalanceForRentExemption(82);
    await sendAndConfirmTransaction(
      provider.connection,
      new Transaction().add(
        SystemProgram.createAccount({
          fromPubkey: payer.publicKey,
          newAccountPubkey: freezeMint.publicKey,
          space: 82,
          lamports: freezeLamports,
          programId: TOKEN_PROGRAM_ID,
        }),
        createInitializeMint2Instruction(
          freezeMint.publicKey,
          6,
          mintAuthority.publicKey,
          payer.publicKey,
          TOKEN_PROGRAM_ID
        )
      ),
      [payer, freezeMint]
    );

    try {
      await openLockWith(freezeMint.publicKey, TOKEN_PROGRAM_ID, 9);
      assert.fail("freeze authority mint must be rejected");
    } catch (err) {
      assert.include(String(err), "UnsupportedMintExtension");
    }
  });

  it("rejects a loan currency with a freeze authority or a 2022 program", async () => {
    // Freeze authority on the loan currency: rejected even on localnet,
    // where any classic mint is otherwise accepted.
    const freezeLoan = web3.Keypair.generate();
    const lamports = await provider.connection.getMinimumBalanceForRentExemption(82);
    await sendAndConfirmTransaction(
      provider.connection,
      new Transaction().add(
        SystemProgram.createAccount({
          fromPubkey: payer.publicKey,
          newAccountPubkey: freezeLoan.publicKey,
          space: 82,
          lamports,
          programId: TOKEN_PROGRAM_ID,
        }),
        createInitializeMint2Instruction(
          freezeLoan.publicKey,
          6,
          mintAuthority.publicKey,
          payer.publicKey,
          TOKEN_PROGRAM_ID
        )
      ),
      [payer, freezeLoan]
    );
    try {
      await openLockWith(mint, TOKEN_PROGRAM_ID, 12, DEFAULT_BOUNDS, {
        mint: freezeLoan.publicKey,
        program: TOKEN_PROGRAM_ID,
      });
      assert.fail("freeze-authority loan mint must be rejected");
    } catch (err) {
      assert.include(String(err), "UnsupportedMintExtension");
    }

    // A Token-2022 loan currency: the typed loan_token_program account
    // rejects any program but classic SPL.
    const mint2022Loan = await createMint(
      provider.connection,
      payer,
      mintAuthority.publicKey,
      null,
      6,
      web3.Keypair.generate(),
      undefined,
      TOKEN_2022_PROGRAM_ID
    );
    try {
      await openLockWith(mint, TOKEN_PROGRAM_ID, 13, DEFAULT_BOUNDS, {
        mint: mint2022Loan,
        program: TOKEN_2022_PROGRAM_ID,
      });
      assert.fail("a Token-2022 loan currency must be rejected");
    } catch (err) {
      assert.include(String(err), "InvalidProgramId");
    }
  });
});
