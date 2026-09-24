use crate::*;
use anchor_spl::{
    memo::Memo,
    token::Token,
    token_interface::{close_account, CloseAccount, Mint, TokenAccount, TokenInterface},
};
use util::{
    close, harvest_fees, is_closed, parse_remaining_accounts, transfer_to_user2, AccountsType,
    MemoTransferContext, ParsedRemainingAccounts, TRANSFER_MEMO_CLOSE_ESCROW,
};

/// Accounts for [locker::close_vesting_escrow].
#[derive(Accounts)]
#[event_cpi]
pub struct CloseVestingEscrowCtx<'info> {
    /// Escrow.
    #[account(
        mut,
        has_one = creator,
        close = creator,
    )]
    pub escrow: AccountLoader<'info, VestingEscrow>,

    /// CHECK: escrow metadata
    #[account(
        mut,
        seeds = [
            b"escrow_metadata".as_ref(),
            escrow.key().as_ref()
        ],
        bump,
    )]
    pub escrow_metadata: AccountInfo<'info>,

    /// Mint.
    #[account(mut)]
    pub token_mint: Box<InterfaceAccount<'info, Mint>>,

    /// CHECK: Escrow Token Account.
    #[account(mut)]
    pub escrow_token: AccountInfo<'info>,

    #[account(mut)]
    pub creator_token: Box<InterfaceAccount<'info, TokenAccount>>,

    /// Creator.
    #[account(mut)]
    pub creator: Signer<'info>,

    /// Token program.
    pub token_program: Interface<'info, TokenInterface>,

    /// Memo program.
    pub memo_program: Program<'info, Memo>,

    /// Loan currency mint. Required when the escrow is a loan lock.
    pub loan_mint: Option<Box<InterfaceAccount<'info, Mint>>>,

    /// Escrow loan token account, closed here so its rent is not stranded.
    /// Must be empty; sweep recovers any strays first.
    #[account(mut)]
    pub escrow_loan_token: Option<Box<InterfaceAccount<'info, TokenAccount>>>,

    /// Loan token program (classic SPL). Required when loan-enabled.
    pub loan_token_program: Option<Program<'info, Token>>,
}

pub fn handle_close_vesting_escrow<'c: 'info, 'info>(
    ctx: Context<'_, '_, 'c, 'info, CloseVestingEscrowCtx<'info>>,
    remaining_accounts_info: Option<RemainingAccountsInfo>,
) -> Result<()> {
    let escrow = ctx.accounts.escrow.load()?;
    // if escrow is not cancelled, we need to close escrow token account
    if escrow.cancelled_at == 0 {
        if escrow.is_loan_enabled() {
            // A loan lock closes only from a terminal state: never while an
            // offer is live or a loan is Active, and only once the recipient
            // has claimed everything a seizure left them.
            let state = escrow.loan_state()?;
            require!(
                state == LoanState::Idle || state == LoanState::Defaulted,
                LockerError::WrongLoanState
            );
            require!(
                escrow.is_claimed_terminal_amount()?,
                LockerError::ClaimingIsNotFinished
            );
        } else {
            require!(
                escrow.is_claimed_full_amount()?,
                LockerError::ClaimingIsNotFinished
            );
        }
        let escrow_token =
            anchor_spl::associated_token::get_associated_token_address_with_program_id(
                &ctx.accounts.escrow.key(),
                &escrow.token_mint,
                &ctx.accounts.token_program.key(),
            );
        require!(
            escrow_token == ctx.accounts.escrow_token.key(),
            LockerError::InvalidEscrowTokenAddress
        );

        let amount = anchor_spl::token::accessor::amount(&ctx.accounts.escrow_token)?;
        if amount > 0 {
            // Transfer the remaining amount to the creator, in case someone wrongly send token to escrow_token
            let mut remaining_accounts = &ctx.remaining_accounts[..];
            let parsed_transfer_hook_accounts = match remaining_accounts_info {
                Some(info) => parse_remaining_accounts(
                    &mut remaining_accounts,
                    &info.slices,
                    &[AccountsType::TransferHookEscrow],
                )?,
                None => ParsedRemainingAccounts::default(),
            };
            transfer_to_user2(
                &ctx.accounts.escrow,
                &ctx.accounts.token_mint,
                &ctx.accounts.escrow_token,
                &ctx.accounts.creator_token,
                &ctx.accounts.token_program,
                Some(MemoTransferContext {
                    memo_program: &ctx.accounts.memo_program,
                    memo: TRANSFER_MEMO_CLOSE_ESCROW.as_bytes(),
                }),
                amount,
                parsed_transfer_hook_accounts.transfer_hook_escrow,
            )?;
        }

        // Do fee harvesting
        harvest_fees(
            &ctx.accounts.token_program,
            &ctx.accounts.escrow_token,
            &ctx.accounts.token_mint,
        )?;

        // close escrow token
        let escrow_seeds = escrow_seeds!(escrow);
        close_account(CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            CloseAccount {
                account: ctx.accounts.escrow_token.to_account_info(),
                destination: ctx.accounts.creator.to_account_info(),
                authority: ctx.accounts.escrow.to_account_info(),
            },
            &[&escrow_seeds[..]],
        ))?;

        // A loan lock also owns a loan-token ATA; close it so its rent is
        // not stranded. It must be empty — sweep recovers strays first.
        if escrow.is_loan_enabled() {
            let loan_mint = ctx
                .accounts
                .loan_mint
                .as_ref()
                .ok_or(LockerError::InvalidParams)?;
            let escrow_loan_token = ctx
                .accounts
                .escrow_loan_token
                .as_ref()
                .ok_or(LockerError::InvalidParams)?;
            let loan_token_program = ctx
                .accounts
                .loan_token_program
                .as_ref()
                .ok_or(LockerError::InvalidParams)?;
            require_keys_eq!(
                loan_mint.key(),
                escrow.loan_mint,
                LockerError::InvalidLoanMint
            );
            let expected = anchor_spl::associated_token::get_associated_token_address_with_program_id(
                &ctx.accounts.escrow.key(),
                &escrow.loan_mint,
                &Token::id(),
            );
            require_keys_eq!(
                expected,
                escrow_loan_token.key(),
                LockerError::InvalidEscrowTokenAddress
            );
            require!(
                escrow_loan_token.amount == 0,
                LockerError::EscrowLoanTokenNotEmpty
            );
            close_account(CpiContext::new_with_signer(
                loan_token_program.to_account_info(),
                CloseAccount {
                    account: escrow_loan_token.to_account_info(),
                    destination: ctx.accounts.creator.to_account_info(),
                    authority: ctx.accounts.escrow.to_account_info(),
                },
                &[&escrow_seeds[..]],
            ))?;
        }
    }

    // close escrow metadata
    if !is_closed(&ctx.accounts.escrow_metadata) {
        close(
            ctx.accounts.escrow_metadata.clone(),
            ctx.accounts.creator.to_account_info(),
        )?;
    }

    emit_cpi!(EventCloseVestingEscrow {
        escrow: ctx.accounts.escrow.key(),
    });
    Ok(())
}
