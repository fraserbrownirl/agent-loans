use anchor_lang::prelude::*;

#[event]
pub struct EventCreateVestingEscrow {
    pub vesting_start_time: u64,
    pub cliff_time: u64,
    pub frequency: u64,
    pub cliff_unlock_amount: u64,
    pub amount_per_period: u64,
    pub number_of_period: u64,
    pub update_recipient_mode: u8,
    pub cancel_mode: u8,
    pub recipient: Pubkey,
    pub escrow: Pubkey,
}

#[event]
pub struct EventCreateRootEscrow {
    pub root_escrow: Pubkey,
    pub max_claim_amount: u64,
    pub max_escrow: u64,
    pub version: u64,
    pub root: [u8; 32],
}

#[event]
pub struct EventClaim {
    pub amount: u64,
    pub current_ts: u64,
    pub escrow: Pubkey,
}

#[event]
pub struct EventClaimV3 {
    pub amount: u64,
    pub current_ts: u64,
    pub escrow: Pubkey,
    pub vesting_start_time: u64,
    pub cliff_time: u64,
    pub frequency: u64,
    pub cliff_unlock_amount: u64,
    pub amount_per_period: u64,
    pub number_of_period: u64,
    pub recipient: Pubkey,
}

#[event]
pub struct EventUpdateVestingEscrowRecipient {
    pub escrow: Pubkey,
    pub old_recipient: Pubkey,
    pub new_recipient: Pubkey,
    pub signer: Pubkey,
}

#[event]
pub struct EventCancelVestingEscrow {
    pub escrow: Pubkey,
    pub signer: Pubkey,
    pub claimable_amount: u64,
    pub remaining_amount: u64,
    pub cancelled_at: u64,
}

#[event]
pub struct EventCancelVestingEscrowV3 {
    pub escrow: Pubkey,
    pub signer: Pubkey,
    pub remaining_amount: u64,
    pub cancelled_at: u64,
}

#[event]
pub struct EventCloseVestingEscrow {
    pub escrow: Pubkey,
}

#[event]
pub struct EventCloseClaimStatus {
    pub escrow: Pubkey,
    pub recipient: Pubkey,
    pub rent_receiver: Pubkey,
}

#[event]
pub struct EventFundRootEscrow {
    pub root_escrow: Pubkey,
    pub funded_amount: u64,
}

#[event]
pub struct EventOfferPublished {
    pub escrow: Pubkey,
    pub offer_nonce: u64,
    pub principal: u64,
    pub repay_amount: u64,
    pub maturity: i64,
    pub offer_expiry: i64,
}

#[event]
pub struct EventOfferWithdrawn {
    pub escrow: Pubkey,
    pub offer_nonce: u64,
}

#[event]
pub struct EventFilled {
    pub escrow: Pubkey,
    pub lender: Pubkey,
    pub principal: u64,
    pub offer_nonce: u64,
    pub funded_at: i64,
}

#[event]
pub struct EventSettled {
    pub escrow: Pubkey,
    pub amount: u64,
    pub repaid: u64,
    /// Cycle identity: a payment belongs to exactly one (escrow, nonce) loan.
    pub offer_nonce: u64,
}

#[event]
pub struct EventRepaid {
    pub escrow: Pubkey,
    pub offer_nonce: u64,
}

#[event]
pub struct EventDefaulted {
    pub escrow: Pubkey,
    pub lender: Pubkey,
    pub seized_amount: u64,
    pub repaid: u64,
    /// Cycle identity, as on EventSettled.
    pub offer_nonce: u64,
}

#[event]
pub struct EventSwept {
    pub escrow: Pubkey,
    /// Stray lamports swept.
    pub amount: u64,
    /// Stray loan-mint base units swept.
    pub loan_amount: u64,
}
