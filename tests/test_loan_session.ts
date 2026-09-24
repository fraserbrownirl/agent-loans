import * as anchor from "@coral-xyz/anchor";
import { BN, web3 } from "@coral-xyz/anchor";
import {
  ASSOCIATED_TOKEN_PROGRAM_ID,
  createAssociatedTokenAccountIdempotent,
  createInitializeMint2Instruction,
  createMint,
  createTransferCheckedInstruction,
  getAccount,
  getAssociatedTokenAddressSync,
  mintTo,
  TOKEN_PROGRAM_ID,
} from "@solana/spl-token";
import { sha256 } from "js-sha256";
import { assert } from "chai";
import { createAndFundWallet, sleep } from "./common";
import { createLockerProgram } from "./locker_utils";
import {
  sendAndConfirmTransaction,
  SystemProgram,
  Transaction,
  TransactionInstruction,
} from "@solana/web3.js";

const provider = anchor.AnchorProvider.env();
provider.opts.commitment = "confirmed";

const PROGRAM_ID = new web3.PublicKey(
  "Fvm8Z25vd1Yauj6GB4jsrW7jJyUdNYGeDCWYqcuTtDek"
);
const MEMO_PROGRAM = new web3.PublicKey(
  "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr"
);
// Real fogo session-manager address; a mock is loaded here via test genesis.
const SESSION_MANAGER = new web3.PublicKey(
  "SesswvJ7puvAgpyqp7N8HnjNnvpnS8447tKNF3sPgbC"
);
const SESSION_DISCRIMINATOR = Buffer.from([243, 81, 72, 115, 214, 188, 72, 144]);

function u64(n: number | BN): Buffer {
  return Buffer.from(new BN(n).toArray("le", 8));
}

/// Borsh body of a fogo Session (non-anchor layout): V4::Active, live,
/// authorized for the locker program, tokens All, no extras.
function sessionAccountData(
  user: web3.PublicKey,
  sponsor: web3.PublicKey,
  expiration: number
): Buffer {
  return Buffer.concat([
    SESSION_DISCRIMINATOR,
    sponsor.toBuffer(),
    Buffer.from([0]), // major
    Buffer.from([4]), // SessionInfo::V4
    Buffer.from([1]), // V4::Active
    Buffer.alloc(32), // domain_hash
    user.toBuffer(),
    Buffer.from(new BN(expiration).toArray("le", 8)), // expiration i64
    Buffer.from([0]), // AuthorizedPrograms::Specific
    Buffer.from([1, 0, 0, 0]), // vec len 1
    PROGRAM_ID.toBuffer(), // authorized program
    web3.PublicKey.default.toBuffer(), // signer_pda (unchecked by the handler)
    Buffer.from([1]), // AuthorizedTokensWithMints::All
    Buffer.from([0, 0, 0, 0]), // extra: empty vec
  ]);
}

/// Hard offer bounds fixed at open_lock and committed in the schedule hash.
/// Fits this suite's offer: 1_000_000 principal, 1_100_000 repay (exactly
/// 1000 bps), 20-second term, floor cliff 2.
const BOUNDS = {
  maxPrincipal: new BN(1_000_000),
  minTermSecs: new BN(1),
  maxFeeBps: new BN(1_000),
  minFloorCliffSecs: new BN(2),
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
  authority: web3.PublicKey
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
    u64(BOUNDS.maxPrincipal),
    u64(BOUNDS.minTermSecs),
    u64(BOUNDS.maxFeeBps),
    u64(BOUNDS.minFloorCliffSecs),
  ]);
  return Buffer.from(sha256.array(bytes));
}

describe("loan + session claims", () => {
  const program = createLockerProgram();
  let payer: web3.Keypair;
  let recipient: web3.Keypair;
  let lender: web3.Keypair;
  let mint: web3.PublicKey;
  let mintAuthority: web3.Keypair;
  let recipientToken: web3.PublicKey;
  let sessionKey: web3.Keypair;
  // Loan currency: a plain 6-decimal classic-SPL mint as a USDC stand-in.
  let loanMint: web3.PublicKey;
  let lenderLoanToken: web3.PublicKey;
  let recipientLoanToken: web3.PublicKey;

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
      BigInt(total.toString())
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
      BigInt(5_000_000)
    );
    recipientLoanToken = await createAssociatedTokenAccountIdempotent(
      provider.connection,
      payer,
      loanMint,
      recipient.publicKey
    );

    // Session account owned by the (mock) session manager, authorizing the
    // locker program to act for `recipient`.
    sessionKey = web3.Keypair.generate();
    const data = sessionAccountData(
      recipient.publicKey,
      payer.publicKey,
      Math.floor(Date.now() / 1000) + 3600
    );
    const sessionLamports =
      await provider.connection.getMinimumBalanceForRentExemption(data.length);
    const sessionTx = new Transaction()
      .add(
        SystemProgram.createAccount({
          fromPubkey: payer.publicKey,
          newAccountPubkey: sessionKey.publicKey,
          space: data.length,
          lamports: sessionLamports,
          programId: SESSION_MANAGER,
        })
      )
      .add(
        new TransactionInstruction({
          programId: SESSION_MANAGER,
          keys: [
            { pubkey: sessionKey.publicKey, isSigner: false, isWritable: true },
          ],
          data,
        })
      );
    await sendAndConfirmTransaction(provider.connection, sessionTx, [
      payer,
      sessionKey,
    ]);
  });

  it("gates session claims by loan state: idle ok, active rejected, idle again", async () => {
    const now = Math.floor(Date.now() / 1000);
    const start = new BN(now);
    const cliff = new BN(now);
    const frequency = new BN(2);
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
      authority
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
        ...BOUNDS,
      })
      .accounts({
        payer: payer.publicKey,
        base,
        escrow,
        tokenMint: mint,
        escrowToken,
        recipient: recipient.publicKey,
        loanMint,
        escrowLoanToken: getAssociatedTokenAddressSync(loanMint, escrow, true),
        loanTokenProgram: TOKEN_PROGRAM_ID,
        tokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([payer])
      .rpc();

    await mintTo(
      provider.connection,
      payer,
      mint,
      escrowToken,
      mintAuthority,
      BigInt(total.toString())
    );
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

    const claimWithSession = () =>
      program.methods
        .claimWithSession(new BN("18446744073709551615"), null)
        .accounts({
          escrow,
          tokenMint: mint,
          escrowToken,
          signerOrSession: sessionKey.publicKey,
          recipientToken,
          memoProgram: MEMO_PROGRAM,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .signers([sessionKey])
        .rpc();

    // Idle: the session path itself works and claims the cliff amount.
    const beforeFirst = await getAccount(provider.connection, recipientToken);
    await claimWithSession();
    const afterFirst = await getAccount(provider.connection, recipientToken);
    assert.equal(
      Number(afterFirst.amount - beforeFirst.amount),
      cliffAmount.toNumber(),
      "idle session claim should pay the cliff"
    );

    // Offer + fill -> Active. Constraints: expiry < maturity <= final unlock
    // (cliff + periods * frequency = now + 20).
    const expiry = new BN(now + 10);
    const maturity = new BN(now + 20);
    await program.methods
      .publishOffer({
        principal: new BN(1_000_000),
        repayAmount: new BN(1_100_000),
        maturity,
        offerExpiry: expiry,
        floorBps: 5_000,
        floorCliffSecs: new BN(2),
      })
      .accounts({
        escrow,
        offerAuthority: recipient.publicKey,
      })
      .signers([recipient])
      .rpc();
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

    // Active: the session claim must fail with the loan-state error — not a
    // session error — proving the gate, not the auth, rejected it.
    try {
      await claimWithSession();
      assert.fail("session claim during an active loan must fail");
    } catch (err) {
      assert.include(String(err), "WrongLoanState");
    }

    // Repay + settle -> Idle. Repayment is a plain token transfer to the
    // escrow's loan ATA; the 100_000 fee comes from a top-up.
    await mintTo(
      provider.connection,
      payer,
      loanMint,
      recipientLoanToken,
      mintAuthority,
      BigInt(100_000)
    );
    await sendAndConfirmTransaction(
      provider.connection,
      new Transaction().add(
        createTransferCheckedInstruction(
          recipientLoanToken,
          loanMint,
          getAssociatedTokenAddressSync(loanMint, escrow, true),
          recipient.publicKey,
          BigInt(1_100_000),
          6
        )
      ),
      [recipient]
    );
    await program.methods
      .settle()
      .accounts({
        escrow,
        payer: payer.publicKey,
        lender: lender.publicKey,
        recipient: recipient.publicKey,
        loanMint,
        escrowLoanToken: getAssociatedTokenAddressSync(loanMint, escrow, true),
        lenderLoanToken,
        recipientLoanToken,
        loanTokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([payer])
      .rpc();

    // Idle again: wait out one vesting period and claim through the session.
    await sleep(2500);
    const beforeSecond = await getAccount(provider.connection, recipientToken);
    await claimWithSession();
    const afterSecond = await getAccount(provider.connection, recipientToken);
    assert.isAbove(
      Number(afterSecond.amount - beforeSecond.amount),
      0,
      "idle session claim after settle should pay newly unlocked tokens"
    );
  });
});
