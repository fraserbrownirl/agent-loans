use anchor_spl::token::{Token, TokenAccount};

use crate::util::token::transfer_to_user;
use crate::*;

#[event_cpi]
#[derive(Accounts)]
pub struct ClaimCtx<'info> {
    /// Escrow.
    #[account(
        mut,
        has_one = recipient,
        constraint = escrow.load()?.cancelled_at == 0 @ LockerError::AlreadyCancelled
    )]
    pub escrow: AccountLoader<'info, VestingEscrow>,

    /// Escrow Token Account.
    #[account(
        mut,
        associated_token::mint = escrow.load()?.token_mint,
        associated_token::authority = escrow
    )]
    pub escrow_token: Box<Account<'info, TokenAccount>>,

    /// Recipient. A loan lock pays this account without its signature.
    /// CHECK: loan locks check the destination owner; other locks require this signature.
    #[account(mut)]
    pub recipient: UncheckedAccount<'info>,

    /// Recipient Token Account.
    #[account(
        mut,
        constraint = recipient_token.key() != escrow_token.key() @ LockerError::InvalidRecipientTokenAccount
    )]
    pub recipient_token: Box<Account<'info, TokenAccount>>,

    /// Token program.
    pub token_program: Program<'info, Token>,
}

pub fn handle_claim(ctx: Context<ClaimCtx>, max_amount: u64) -> Result<()> {
    let mut escrow = ctx.accounts.escrow.load_mut()?;
    escrow.enforce_claim(
        ctx.accounts.recipient.is_signer,
        ctx.accounts.recipient_token.owner,
        ctx.accounts.recipient.key(),
    )?;

    let amount = escrow.claim(max_amount)?;
    drop(escrow);

    transfer_to_user(
        &ctx.accounts.escrow,
        &ctx.accounts.escrow_token,
        &ctx.accounts.recipient_token,
        &ctx.accounts.token_program,
        amount,
    )?;

    let current_ts = Clock::get()?.unix_timestamp as u64;
    emit_cpi!(EventClaim {
        amount,
        current_ts,
        escrow: ctx.accounts.escrow.key(),
    });
    Ok(())
}
