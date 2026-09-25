use anchor_lang::solana_program::hash::hashv;
use anchor_spl::associated_token::AssociatedToken;
use anchor_spl::token::Token;
use anchor_spl::token_interface::{
    close_account, transfer_checked, CloseAccount, Mint, TokenAccount, TokenInterface,
    TransferChecked,
};

use crate::safe_math::SafeMath;
use crate::*;

pub const BASE_SEED: &[u8] = b"base";

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct OpenLockParams {
    pub vesting_start_time: u64,
    pub cliff_time: u64,
    pub frequency: u64,
    pub cliff_unlock_amount: u64,
    pub amount_per_period: u64,
    pub number_of_period: u64,
    /// Pubkey::default() means the recipient.
    pub offer_authority: Pubkey,
    /// Hard bounds on any offer published for this lock, committed in the
    /// schedule hash so the escrow address pins them.
    pub max_principal: u64,
    pub min_term_secs: u64,
    pub max_fee_bps: u64,
    pub min_floor_cliff_secs: u64,
}

impl OpenLockParams {
    pub fn resolved_authority(&self, recipient: Pubkey) -> Pubkey {
        if self.offer_authority == Pubkey::default() {
            recipient
        } else {
            self.offer_authority
        }
    }

    pub fn schedule_hash(&self, recipient: Pubkey, mint: Pubkey) -> [u8; 32] {
        let authority = self.resolved_authority(recipient);
        hashv(&[
            recipient.as_ref(),
            mint.as_ref(),
            &self.vesting_start_time.to_le_bytes(),
            &self.cliff_time.to_le_bytes(),
            &self.frequency.to_le_bytes(),
            &self.cliff_unlock_amount.to_le_bytes(),
            &self.amount_per_period.to_le_bytes(),
            &self.number_of_period.to_le_bytes(),
            authority.as_ref(),
            &self.max_principal.to_le_bytes(),
            &self.min_term_secs.to_le_bytes(),
            &self.max_fee_bps.to_le_bytes(),
            &self.min_floor_cliff_secs.to_le_bytes(),
        ])
        .to_bytes()
    }
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct PublishOfferParams {
    pub principal: u64,
    pub repay_amount: u64,
    pub maturity: i64,
    pub offer_expiry: i64,
    pub floor_bps: u16,
    pub floor_cliff_secs: u64,
}

#[event_cpi]
#[derive(Accounts)]
#[instruction(params: OpenLockParams)]
pub struct OpenLockCtx<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,

    /// CHECK: address is the schedule. Derived in the handler from params.
    pub base: UncheckedAccount<'info>,

    #[account(
        init,
        seeds = [b"escrow".as_ref(), base.key().as_ref()],
        bump,
        payer = payer,
        space = 8 + VestingEscrow::INIT_SPACE
    )]
    pub escrow: AccountLoader<'info, VestingEscrow>,

    pub token_mint: Box<InterfaceAccount<'info, Mint>>,

    /// init_if_needed, not init: the funding flow tells wallets to create
    /// this ATA and transfer into it, so it can already exist — a racing or
    /// retried deposit, a griefer pre-creating it to brick the schedule, or
    /// an orphan left by a cancelled predecessor of this exact schedule (the
    /// re-opened escrow PDA is the ATA's authority, so the balance
    /// re-attaches to this lock).
    #[account(
        init_if_needed,
        payer = payer,
        associated_token::mint = token_mint,
        associated_token::authority = escrow,
        associated_token::token_program = token_program
    )]
    pub escrow_token: Box<InterfaceAccount<'info, TokenAccount>>,

    /// CHECK: recorded as the recipient. Signs only when the vault this
    /// instruction attaches already holds a balance — binding pre-existing
    /// funds as collateral needs the fund owner's consent (audit R2).
    pub recipient: UncheckedAccount<'info>,

    /// Loan currency mint (USDC). Pinned per build; always classic SPL.
    pub loan_mint: Box<InterfaceAccount<'info, Mint>>,

    /// Repayments accumulate here; settle pays the lender from it. A plain
    /// token transfer to this address is a repayment — no instruction needed.
    /// init_if_needed for the same reason as escrow_token above.
    #[account(
        init_if_needed,
        payer = payer,
        associated_token::mint = loan_mint,
        associated_token::authority = escrow,
        associated_token::token_program = loan_token_program
    )]
    pub escrow_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    pub loan_token_program: Program<'info, Token>,

    pub token_program: Interface<'info, TokenInterface>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

pub fn handle_open_lock(ctx: Context<OpenLockCtx>, params: OpenLockParams) -> Result<()> {
    crate::util::validate_loan_mint(&ctx.accounts.token_mint)?;
    crate::util::validate_loan_currency(&ctx.accounts.loan_mint)?;

    let schedule = CreateVestingEscrowParameters {
        vesting_start_time: params.vesting_start_time,
        cliff_time: params.cliff_time,
        frequency: params.frequency,
        cliff_unlock_amount: params.cliff_unlock_amount,
        amount_per_period: params.amount_per_period,
        number_of_period: params.number_of_period,
        update_recipient_mode: UpdateRecipientMode::NeitherCreatorOrRecipient as u8,
        cancel_mode: CancelMode::NeitherCreatorOrRecipient as u8,
    };
    schedule.validate()?;
    require!(
        schedule.get_total_deposit_amount()? > 0,
        LockerError::AmountIsZero
    );
    // A zero cap would silently brick publish_offer for this lock.
    require!(params.max_principal > 0, LockerError::InvalidOfferTerms);

    // Permissionless only while the vault is empty. Attaching a vault that
    // already holds a balance binds those funds as collateral for the full
    // term — without this check a stranger could re-open a schedule the
    // recipient cancelled over the recipient's late deposit, and the crank
    // would confirm it, overriding the withdrawal (audit R2). The
    // fresh-vault path stays permissionless: /lock is service-paid on the
    // agent's behalf.
    if ctx.accounts.escrow_token.amount > 0 {
        require!(
            ctx.accounts.recipient.is_signer,
            LockerError::MissingRecipientSignature
        );
    }

    let recipient = ctx.accounts.recipient.key();
    let mint = ctx.accounts.token_mint.key();
    let hash = params.schedule_hash(recipient, mint);
    let (base, _bump) = Pubkey::find_program_address(
        &[BASE_SEED, recipient.as_ref(), mint.as_ref(), hash.as_ref()],
        ctx.program_id,
    );
    require_keys_eq!(ctx.accounts.base.key(), base, LockerError::InvalidParams);

    let token_program_flag = token_program_flag_of(&ctx.accounts.token_mint.to_account_info())?;
    let authority = params.resolved_authority(recipient);

    let mut escrow = ctx.accounts.escrow.load_init()?;
    escrow.init(
        params.vesting_start_time,
        params.cliff_time,
        params.frequency,
        params.cliff_unlock_amount,
        params.amount_per_period,
        params.number_of_period,
        recipient,
        mint,
        ctx.accounts.payer.key(),
        base,
        ctx.bumps.escrow,
        CancelMode::NeitherCreatorOrRecipient as u8,
        CancelMode::NeitherCreatorOrRecipient as u8,
        token_program_flag,
    );
    escrow.loan_enabled = 1;
    escrow.loan_state = LoanState::Unfunded as u8;
    escrow.offer_authority = authority;
    escrow.max_principal = params.max_principal;
    escrow.min_term_secs = params.min_term_secs;
    escrow.max_fee_bps = params.max_fee_bps;
    escrow.min_floor_cliff_secs = params.min_floor_cliff_secs;
    escrow.loan_mint = ctx.accounts.loan_mint.key();
    Ok(())
}

#[derive(Accounts)]
pub struct ConfirmLockCtx<'info> {
    #[account(mut, has_one = recipient, has_one = token_mint)]
    pub escrow: AccountLoader<'info, VestingEscrow>,

    pub token_mint: Box<InterfaceAccount<'info, Mint>>,

    #[account(
        mut,
        associated_token::mint = token_mint,
        associated_token::authority = escrow,
        associated_token::token_program = token_program
    )]
    pub escrow_token: Box<InterfaceAccount<'info, TokenAccount>>,

    /// CHECK: receives excess tokens. Must match the escrow recipient.
    #[account(mut)]
    pub recipient: UncheckedAccount<'info>,

    #[account(
        mut,
        token::mint = token_mint,
        token::authority = recipient,
        token::token_program = token_program
    )]
    pub recipient_token: Box<InterfaceAccount<'info, TokenAccount>>,

    pub token_program: Interface<'info, TokenInterface>,
}

pub fn handle_confirm_lock(ctx: Context<ConfirmLockCtx>) -> Result<()> {
    let escrow = ctx.accounts.escrow.load()?;
    require!(escrow.is_loan_enabled(), LockerError::LoanNotEnabled);
    escrow.require_loan_state(LoanState::Unfunded)?;
    let total = escrow.total_locked()?;
    let balance = ctx.accounts.escrow_token.amount;
    require!(balance >= total, LockerError::InsufficientLockedBalance);
    let excess = balance.safe_sub(total)?;
    let bump = escrow.escrow_bump;
    let base = escrow.base;
    drop(escrow);

    if excess > 0 {
        let bump_seed = [bump];
        let seeds: [&[u8]; 3] = [b"escrow", base.as_ref(), &bump_seed];
        token_transfer(
            &ctx.accounts.token_program.to_account_info(),
            &ctx.accounts.escrow_token.to_account_info(),
            &ctx.accounts.token_mint,
            &ctx.accounts.recipient_token.to_account_info(),
            &ctx.accounts.escrow,
            excess,
            &seeds,
        )?;
    }

    let mut escrow = ctx.accounts.escrow.load_mut()?;
    escrow.loan_state = LoanState::Idle as u8;
    Ok(())
}

#[derive(Accounts)]
pub struct CancelUnfundedCtx<'info> {
    #[account(mut, has_one = recipient, has_one = token_mint, has_one = loan_mint, close = recipient)]
    pub escrow: AccountLoader<'info, VestingEscrow>,

    pub token_mint: Box<InterfaceAccount<'info, Mint>>,

    #[account(
        mut,
        associated_token::mint = token_mint,
        associated_token::authority = escrow,
        associated_token::token_program = token_program
    )]
    pub escrow_token: Box<InterfaceAccount<'info, TokenAccount>>,

    /// Rent and any tokens return here — and only the recipient may cancel.
    /// A permissionless cancel lets any wallet close the escrow while a
    /// funding transfer is in flight: the late deposit re-creates the vault
    /// ATA under the dead escrow PDA, stranding the collateral and bricking
    /// the schedule.
    #[account(mut)]
    pub recipient: Signer<'info>,

    #[account(
        mut,
        token::mint = token_mint,
        token::authority = recipient,
        token::token_program = token_program
    )]
    pub recipient_token: Box<InterfaceAccount<'info, TokenAccount>>,

    pub loan_mint: Box<InterfaceAccount<'info, Mint>>,

    /// Closed here so its rent is not stranded with the escrow. Must be
    /// empty; an unfunded lock can still hold stray loan tokens, which sweep
    /// recovers first.
    #[account(
        mut,
        associated_token::mint = loan_mint,
        associated_token::authority = escrow,
        associated_token::token_program = loan_token_program
    )]
    pub escrow_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    pub loan_token_program: Program<'info, Token>,

    pub token_program: Interface<'info, TokenInterface>,
}

pub fn handle_cancel_unfunded(ctx: Context<CancelUnfundedCtx>) -> Result<()> {
    let escrow = ctx.accounts.escrow.load()?;
    require!(escrow.is_loan_enabled(), LockerError::LoanNotEnabled);
    escrow.require_loan_state(LoanState::Unfunded)?;
    let amount = ctx.accounts.escrow_token.amount;
    require!(
        ctx.accounts.escrow_loan_token.amount == 0,
        LockerError::EscrowLoanTokenNotEmpty
    );
    let bump = escrow.escrow_bump;
    let base = escrow.base;
    drop(escrow);

    if amount > 0 {
        let bump_seed = [bump];
        let seeds: [&[u8]; 3] = [b"escrow", base.as_ref(), &bump_seed];
        token_transfer(
            &ctx.accounts.token_program.to_account_info(),
            &ctx.accounts.escrow_token.to_account_info(),
            &ctx.accounts.token_mint,
            &ctx.accounts.recipient_token.to_account_info(),
            &ctx.accounts.escrow,
            amount,
            &seeds,
        )?;
    }

    // Every account this lock created must be closed here: an orphaned
    // collateral ATA strands its rent forever (its authority is the escrow
    // PDA, which is gone once this instruction ends) and bricks the
    // schedule — a fresh open_lock for the same schedule would init an ATA
    // that already exists.
    let bump_seed = [bump];
    let seeds: [&[u8]; 3] = [b"escrow", base.as_ref(), &bump_seed];
    close_account(CpiContext::new_with_signer(
        ctx.accounts.token_program.to_account_info(),
        CloseAccount {
            account: ctx.accounts.escrow_token.to_account_info(),
            destination: ctx.accounts.recipient.to_account_info(),
            authority: ctx.accounts.escrow.to_account_info(),
        },
        &[&seeds],
    ))?;
    close_account(CpiContext::new_with_signer(
        ctx.accounts.loan_token_program.to_account_info(),
        CloseAccount {
            account: ctx.accounts.escrow_loan_token.to_account_info(),
            destination: ctx.accounts.recipient.to_account_info(),
            authority: ctx.accounts.escrow.to_account_info(),
        },
        &[&seeds],
    ))?;
    Ok(())
}

#[event_cpi]
#[derive(Accounts)]
pub struct PublishOfferCtx<'info> {
    #[account(mut)]
    pub escrow: AccountLoader<'info, VestingEscrow>,

    #[account(mut, constraint = offer_authority.key() == escrow.load()?.offer_authority @ LockerError::NotPermitToDoThisAction)]
    pub offer_authority: Signer<'info>,
}

pub fn handle_publish_offer(ctx: Context<PublishOfferCtx>, params: PublishOfferParams) -> Result<()> {
    let mut escrow = ctx.accounts.escrow.load_mut()?;
    require!(escrow.is_loan_enabled(), LockerError::LoanNotEnabled);
    let now = Clock::get()?.unix_timestamp;
    let state = escrow.loan_state()?;
    let expired_offer = state == LoanState::Offered && now >= escrow.offer_expiry;
    require!(
        state == LoanState::Idle || expired_offer,
        LockerError::WrongLoanState
    );

    require!(params.principal > 0, LockerError::InvalidOfferTerms);
    require!(
        params.repay_amount >= params.principal,
        LockerError::InvalidOfferTerms
    );
    require!(
        now < params.offer_expiry
            && params.offer_expiry <= now.saturating_add(MAX_OFFER_EXPIRY_SECS),
        LockerError::InvalidOfferTerms
    );
    require!(
        params.maturity > params.offer_expiry,
        LockerError::InvalidOfferTerms
    );
    let final_unlock = escrow.final_unlock_time()?;
    require!(
        params.maturity >= 0 && (params.maturity as u64) <= final_unlock,
        LockerError::MaturityAfterLockEnd
    );
    require!(params.floor_bps <= 10_000, LockerError::InvalidOfferTerms);
    require!(
        params.floor_cliff_secs >= MIN_FLOOR_CLIFF_SECS,
        LockerError::InvalidOfferTerms
    );
    // Hard bounds fixed at open_lock. The earlier checks guarantee
    // maturity > offer_expiry > now, so the term subtraction cannot
    // underflow.
    require!(
        params.principal <= escrow.max_principal,
        LockerError::InvalidOfferTerms
    );
    require!(
        (params.maturity - now) as u64 >= escrow.min_term_secs,
        LockerError::InvalidOfferTerms
    );
    require!(
        (params.repay_amount - params.principal) as u128 * 10_000
            <= escrow.max_fee_bps as u128 * params.principal as u128,
        LockerError::InvalidOfferTerms
    );
    require!(
        params.floor_cliff_secs >= escrow.min_floor_cliff_secs,
        LockerError::InvalidOfferTerms
    );
    let remaining = escrow
        .total_locked()?
        .safe_sub(escrow.total_claimed_amount)?
        .safe_sub(escrow.seized_amount)?;
    require!(remaining > 0, LockerError::InvalidOfferTerms);

    escrow.offer_nonce = escrow.offer_nonce.safe_add(1)?;
    escrow.principal = params.principal;
    escrow.repay_amount = params.repay_amount;
    escrow.maturity = params.maturity;
    escrow.offer_expiry = params.offer_expiry;
    escrow.floor_bps = params.floor_bps;
    escrow.floor_cliff_secs = params.floor_cliff_secs;
    escrow.lender = Pubkey::default();
    escrow.funded_at = 0;
    escrow.repaid = 0;
    escrow.loan_state = LoanState::Offered as u8;

    let nonce = escrow.offer_nonce;
    let escrow_key = ctx.accounts.escrow.key();
    drop(escrow);
    emit_cpi!(EventOfferPublished {
        escrow: escrow_key,
        offer_nonce: nonce,
        principal: params.principal,
        repay_amount: params.repay_amount,
        maturity: params.maturity,
        offer_expiry: params.offer_expiry,
        floor_bps: params.floor_bps,
        floor_cliff_secs: params.floor_cliff_secs,
    });
    Ok(())
}

#[event_cpi]
#[derive(Accounts)]
pub struct WithdrawOfferCtx<'info> {
    #[account(mut)]
    pub escrow: AccountLoader<'info, VestingEscrow>,

    #[account(mut, constraint = offer_authority.key() == escrow.load()?.offer_authority @ LockerError::NotPermitToDoThisAction)]
    pub offer_authority: Signer<'info>,
}

pub fn handle_withdraw_offer(ctx: Context<WithdrawOfferCtx>) -> Result<()> {
    let mut escrow = ctx.accounts.escrow.load_mut()?;
    require!(escrow.is_loan_enabled(), LockerError::LoanNotEnabled);
    escrow.require_loan_state(LoanState::Offered)?;
    let nonce = escrow.offer_nonce;
    escrow.clear_loan_terms();
    escrow.loan_state = LoanState::Idle as u8;
    let escrow_key = ctx.accounts.escrow.key();
    drop(escrow);
    emit_cpi!(EventOfferWithdrawn {
        escrow: escrow_key,
        offer_nonce: nonce,
    });
    Ok(())
}

#[event_cpi]
#[derive(Accounts)]
pub struct FillCtx<'info> {
    #[account(mut, has_one = recipient, has_one = loan_mint)]
    pub escrow: AccountLoader<'info, VestingEscrow>,

    #[account(mut)]
    pub lender: Signer<'info>,

    /// CHECK: receives principal.
    #[account(mut)]
    pub recipient: UncheckedAccount<'info>,

    pub loan_mint: Box<InterfaceAccount<'info, Mint>>,

    #[account(
        mut,
        token::mint = loan_mint,
        token::authority = lender,
        token::token_program = loan_token_program
    )]
    pub lender_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    /// Created on first fill so an agent never needs to hold the loan mint
    /// before raising.
    #[account(
        init_if_needed,
        payer = lender,
        associated_token::mint = loan_mint,
        associated_token::authority = recipient,
        associated_token::token_program = loan_token_program
    )]
    pub recipient_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    pub loan_token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

pub fn handle_fill(ctx: Context<FillCtx>, expected_nonce: u64) -> Result<()> {
    let mut escrow = ctx.accounts.escrow.load_mut()?;
    require!(escrow.is_loan_enabled(), LockerError::LoanNotEnabled);
    escrow.require_loan_state(LoanState::Offered)?;
    let now = Clock::get()?.unix_timestamp;
    require!(now < escrow.offer_expiry, LockerError::OfferExpired);
    require!(expected_nonce == escrow.offer_nonce, LockerError::NonceMismatch);

    let principal = escrow.principal;
    let nonce = escrow.offer_nonce;
    escrow.lender = ctx.accounts.lender.key();
    escrow.funded_at = now;
    escrow.repaid = 0;
    escrow.loan_state = LoanState::Active as u8;
    drop(escrow);

    transfer_checked(
        CpiContext::new(
            ctx.accounts.loan_token_program.to_account_info(),
            TransferChecked {
                from: ctx.accounts.lender_loan_token.to_account_info(),
                mint: ctx.accounts.loan_mint.to_account_info(),
                to: ctx.accounts.recipient_loan_token.to_account_info(),
                authority: ctx.accounts.lender.to_account_info(),
            },
        ),
        principal,
        ctx.accounts.loan_mint.decimals,
    )?;

    emit_cpi!(EventFilled {
        escrow: ctx.accounts.escrow.key(),
        lender: ctx.accounts.lender.key(),
        principal,
        offer_nonce: nonce,
        funded_at: now,
    });
    Ok(())
}

#[event_cpi]
#[derive(Accounts)]
pub struct SettleCtx<'info> {
    #[account(mut, has_one = recipient, has_one = loan_mint)]
    pub escrow: AccountLoader<'info, VestingEscrow>,

    /// Pays for the payout ATAs if either was closed since fill.
    #[account(mut)]
    pub payer: Signer<'info>,

    /// CHECK: recorded lender. Receives the repayment.
    #[account(mut, constraint = lender.key() == escrow.load()?.lender @ LockerError::NotLender)]
    pub lender: UncheckedAccount<'info>,

    /// CHECK: receives surplus repayments.
    #[account(mut)]
    pub recipient: UncheckedAccount<'info>,

    pub loan_mint: Box<InterfaceAccount<'info, Mint>>,

    #[account(
        mut,
        associated_token::mint = loan_mint,
        associated_token::authority = escrow,
        associated_token::token_program = loan_token_program
    )]
    pub escrow_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    #[account(
        init_if_needed,
        payer = payer,
        associated_token::mint = loan_mint,
        associated_token::authority = lender,
        associated_token::token_program = loan_token_program
    )]
    pub lender_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    #[account(
        init_if_needed,
        payer = payer,
        associated_token::mint = loan_mint,
        associated_token::authority = recipient,
        associated_token::token_program = loan_token_program
    )]
    pub recipient_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    pub loan_token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

pub fn handle_settle(ctx: Context<SettleCtx>) -> Result<()> {
    let settled = settle_read(&ctx.accounts.escrow, &ctx.accounts.escrow_loan_token)?;
    settle_pay(
        &ctx.accounts.escrow,
        &ctx.accounts.loan_token_program,
        &ctx.accounts.loan_mint,
        &ctx.accounts.escrow_loan_token,
        &ctx.accounts.lender_loan_token,
        &ctx.accounts.recipient_loan_token,
        settled.paid,
        settled.surplus,
    )?;
    emit_cpi!(EventSettled {
        escrow: ctx.accounts.escrow.key(),
        amount: settled.paid,
        repaid: settled.repaid,
    });
    if settled.fully_repaid {
        emit_cpi!(EventRepaid {
            escrow: ctx.accounts.escrow.key(),
            offer_nonce: settled.offer_nonce,
        });
    }
    Ok(())
}

#[event_cpi]
#[derive(Accounts)]
pub struct SweepCtx<'info> {
    #[account(mut, has_one = recipient, has_one = loan_mint)]
    pub escrow: AccountLoader<'info, VestingEscrow>,

    /// Pays for the recipient's loan ATA if it does not exist yet.
    #[account(mut)]
    pub payer: Signer<'info>,

    /// CHECK: receives stray lamports and loan tokens while not active.
    #[account(mut)]
    pub recipient: UncheckedAccount<'info>,

    pub loan_mint: Box<InterfaceAccount<'info, Mint>>,

    #[account(
        mut,
        associated_token::mint = loan_mint,
        associated_token::authority = escrow,
        associated_token::token_program = loan_token_program
    )]
    pub escrow_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    #[account(
        init_if_needed,
        payer = payer,
        associated_token::mint = loan_mint,
        associated_token::authority = recipient,
        associated_token::token_program = loan_token_program
    )]
    pub recipient_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    pub loan_token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

pub fn handle_sweep(ctx: Context<SweepCtx>) -> Result<()> {
    let escrow = ctx.accounts.escrow.load()?;
    require!(escrow.is_loan_enabled(), LockerError::LoanNotEnabled);
    require!(
        escrow.loan_state()? != LoanState::Active,
        LockerError::WrongLoanState
    );
    let bump = escrow.escrow_bump;
    let base = escrow.base;
    drop(escrow);

    // Token CPI first; the direct lamport move comes last (see the note in
    // sweep_spendable).
    let loan_amount = ctx.accounts.escrow_loan_token.amount;
    if loan_amount > 0 {
        let bump_seed = [bump];
        let seeds: [&[u8]; 3] = [b"escrow", base.as_ref(), &bump_seed];
        token_transfer(
            &ctx.accounts.loan_token_program.to_account_info(),
            &ctx.accounts.escrow_loan_token.to_account_info(),
            &ctx.accounts.loan_mint,
            &ctx.accounts.recipient_loan_token.to_account_info(),
            &ctx.accounts.escrow,
            loan_amount,
            &seeds,
        )?;
    }
    let amount = sweep_spendable(&ctx.accounts.escrow, &ctx.accounts.recipient.to_account_info())?;
    emit_cpi!(EventSwept {
        escrow: ctx.accounts.escrow.key(),
        amount,
        loan_amount,
    });
    Ok(())
}

#[event_cpi]
#[derive(Accounts)]
pub struct ClaimDefaultCtx<'info> {
    #[account(mut, has_one = token_mint, has_one = recipient, has_one = loan_mint)]
    pub escrow: AccountLoader<'info, VestingEscrow>,

    pub token_mint: Box<InterfaceAccount<'info, Mint>>,

    #[account(
        mut,
        associated_token::mint = token_mint,
        associated_token::authority = escrow,
        associated_token::token_program = token_program
    )]
    pub escrow_token: Box<InterfaceAccount<'info, TokenAccount>>,

    #[account(mut, constraint = lender.key() == escrow.load()?.lender @ LockerError::NotLender)]
    pub lender: Signer<'info>,

    /// Created on first seizure: a lender who never held the collateral
    /// token must still be able to recover from a default. Uniform with
    /// the loan-token payout ATAs below.
    #[account(
        init_if_needed,
        payer = lender,
        associated_token::mint = token_mint,
        associated_token::authority = lender,
        associated_token::token_program = token_program
    )]
    pub lender_token: Box<InterfaceAccount<'info, TokenAccount>>,

    /// CHECK: surplus repayment returns here.
    #[account(mut)]
    pub recipient: UncheckedAccount<'info>,

    pub loan_mint: Box<InterfaceAccount<'info, Mint>>,

    #[account(
        mut,
        associated_token::mint = loan_mint,
        associated_token::authority = escrow,
        associated_token::token_program = loan_token_program
    )]
    pub escrow_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    #[account(
        init_if_needed,
        payer = lender,
        associated_token::mint = loan_mint,
        associated_token::authority = lender,
        associated_token::token_program = loan_token_program
    )]
    pub lender_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    #[account(
        init_if_needed,
        payer = lender,
        associated_token::mint = loan_mint,
        associated_token::authority = recipient,
        associated_token::token_program = loan_token_program
    )]
    pub recipient_loan_token: Box<InterfaceAccount<'info, TokenAccount>>,

    pub loan_token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,

    pub token_program: Interface<'info, TokenInterface>,
}

pub fn handle_claim_default(ctx: Context<ClaimDefaultCtx>) -> Result<()> {
    let settled = settle_read(&ctx.accounts.escrow, &ctx.accounts.escrow_loan_token)?;

    let mut escrow = ctx.accounts.escrow.load_mut()?;
    let now = Clock::get()?.unix_timestamp;
    let past_maturity = now >= escrow.maturity && escrow.repaid < escrow.repay_amount;
    let behind = escrow.is_behind_floor(now)?;
    require!(past_maturity || behind, LockerError::NotDelinquent);

    let seizure = escrow.seizure_amount()?;
    escrow.seized_amount = escrow.seized_amount.safe_add(seizure)?;
    escrow.loan_state = LoanState::Defaulted as u8;
    let bump = escrow.escrow_bump;
    let base = escrow.base;
    let seized_total = escrow.seized_amount;
    let repaid = escrow.repaid;
    drop(escrow);

    if seizure > 0 {
        let bump_seed = [bump];
        let seeds: [&[u8]; 3] = [b"escrow", base.as_ref(), &bump_seed];
        token_transfer(
            &ctx.accounts.token_program.to_account_info(),
            &ctx.accounts.escrow_token.to_account_info(),
            &ctx.accounts.token_mint,
            &ctx.accounts.lender_token.to_account_info(),
            &ctx.accounts.escrow,
            seizure,
            &seeds,
        )?;
    }

    settle_pay(
        &ctx.accounts.escrow,
        &ctx.accounts.loan_token_program,
        &ctx.accounts.loan_mint,
        &ctx.accounts.escrow_loan_token,
        &ctx.accounts.lender_loan_token,
        &ctx.accounts.recipient_loan_token,
        settled.paid,
        settled.surplus,
    )?;

    if settled.paid > 0 {
        emit_cpi!(EventSettled {
            escrow: ctx.accounts.escrow.key(),
            amount: settled.paid,
            repaid,
        });
    }
    emit_cpi!(EventDefaulted {
        escrow: ctx.accounts.escrow.key(),
        lender: ctx.accounts.lender.key(),
        seized_amount: seized_total,
        repaid,
    });
    Ok(())
}

struct SettleOutcome {
    paid: u64,
    surplus: u64,
    repaid: u64,
    fully_repaid: bool,
    offer_nonce: u64,
}

/// Credits loan tokens held by the escrow's loan ATA to `repaid` without
/// moving them. Tokens move in `settle_pay`.
fn settle_read(
    escrow_loader: &AccountLoader<'_, VestingEscrow>,
    escrow_loan_token: &InterfaceAccount<'_, TokenAccount>,
) -> Result<SettleOutcome> {
    let spendable = escrow_loan_token.amount;

    let mut escrow = escrow_loader.load_mut()?;
    require!(escrow.is_loan_enabled(), LockerError::LoanNotEnabled);
    escrow.require_loan_state(LoanState::Active)?;
    let owed = escrow.repay_amount.saturating_sub(escrow.repaid);
    let paid = spendable.min(owed);
    let surplus = spendable.saturating_sub(paid);
    let nonce = escrow.offer_nonce;
    escrow.repaid = escrow.repaid.safe_add(paid)?;
    let repaid = escrow.repaid;
    let fully_repaid = repaid == escrow.repay_amount;
    if fully_repaid {
        escrow.clear_loan_terms();
        escrow.loan_state = LoanState::Idle as u8;
    }
    Ok(SettleOutcome {
        paid,
        surplus,
        repaid,
        fully_repaid,
        offer_nonce: nonce,
    })
}

/// Pays the settled amounts from the escrow's loan ATA: `paid` to the
/// lender, `surplus` (overpayment) back to the recipient.
fn settle_pay<'info>(
    escrow_loader: &AccountLoader<'info, VestingEscrow>,
    loan_token_program: &Program<'info, Token>,
    loan_mint: &InterfaceAccount<'info, Mint>,
    escrow_loan_token: &InterfaceAccount<'info, TokenAccount>,
    lender_loan_token: &InterfaceAccount<'info, TokenAccount>,
    recipient_loan_token: &InterfaceAccount<'info, TokenAccount>,
    paid: u64,
    surplus: u64,
) -> Result<()> {
    if paid == 0 && surplus == 0 {
        return Ok(());
    }
    let escrow = escrow_loader.load()?;
    let bump = escrow.escrow_bump;
    let base = escrow.base;
    drop(escrow);
    let bump_seed = [bump];
    let seeds: [&[u8]; 3] = [b"escrow", base.as_ref(), &bump_seed];
    if paid > 0 {
        token_transfer(
            &loan_token_program.to_account_info(),
            &escrow_loan_token.to_account_info(),
            loan_mint,
            &lender_loan_token.to_account_info(),
            escrow_loader,
            paid,
            &seeds,
        )?;
    }
    if surplus > 0 {
        token_transfer(
            &loan_token_program.to_account_info(),
            &escrow_loan_token.to_account_info(),
            loan_mint,
            &recipient_loan_token.to_account_info(),
            escrow_loader,
            surplus,
            &seeds,
        )?;
    }
    Ok(())
}

/// Moves stray lamports out of the escrow. Direct lamport moves come after
/// every CPI in the instruction: the runtime's balanced-instruction check
/// fails when a CPI sees the latest balance of an account whose lamports
/// were mutated while a counterpart account was not passed along
/// (solana-labs/solana#9711).
fn sweep_spendable<'info>(
    escrow_loader: &AccountLoader<'info, VestingEscrow>,
    recipient: &AccountInfo<'info>,
) -> Result<u64> {
    let rent = Rent::get()?.minimum_balance(escrow_loader.to_account_info().data_len());
    let balance = escrow_loader.to_account_info().lamports();
    let spendable = balance.saturating_sub(rent);
    move_lamports(&escrow_loader.to_account_info(), recipient, spendable)?;
    Ok(spendable)
}

fn move_lamports<'info>(
    from: &AccountInfo<'info>,
    to: &AccountInfo<'info>,
    amount: u64,
) -> Result<()> {
    if amount == 0 || from.key() == to.key() {
        return Ok(());
    }
    let mut from_lamports = from.try_borrow_mut_lamports()?;
    let mut to_lamports = to.try_borrow_mut_lamports()?;
    **from_lamports = from_lamports
        .checked_sub(amount)
        .ok_or(LockerError::MathOverflow)?;
    **to_lamports = to_lamports
        .checked_add(amount)
        .ok_or(LockerError::MathOverflow)?;
    Ok(())
}

fn token_transfer<'info>(
    token_program: &AccountInfo<'info>,
    from: &AccountInfo<'info>,
    mint: &InterfaceAccount<'info, Mint>,
    to: &AccountInfo<'info>,
    authority: &AccountLoader<'info, VestingEscrow>,
    amount: u64,
    seeds: &[&[u8]; 3],
) -> Result<()> {
    let bump = [seeds[2][0]];
    let signer: [&[u8]; 3] = [seeds[0], seeds[1], &bump];
    transfer_checked(
        CpiContext::new_with_signer(
            token_program.clone(),
            TransferChecked {
                from: from.clone(),
                mint: mint.to_account_info(),
                to: to.clone(),
                authority: authority.to_account_info(),
            },
            &[&signer],
        ),
        amount,
        mint.decimals,
    )
}

fn token_program_flag_of(mint_info: &AccountInfo) -> Result<u8> {
    use anchor_spl::token::spl_token;
    use anchor_spl::token_2022::spl_token_2022;
    match *mint_info.owner {
        id if id == spl_token::ID => Ok(TokenProgramFlag::UseSplToken as u8),
        id if id == spl_token_2022::ID => Ok(TokenProgramFlag::UseToken2022 as u8),
        _ => Err(LockerError::IncorrectTokenProgramId.into()),
    }
}
