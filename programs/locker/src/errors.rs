use anchor_lang::prelude::*;

#[error_code]
#[derive(PartialEq)]
pub enum LockerError {
    #[msg("Math operation overflow")]
    MathOverflow,

    #[msg("Frequency is zero")]
    FrequencyIsZero,

    #[msg("Invalid escrow token address")]
    InvalidEscrowTokenAddress,

    #[msg("Invalid update recipient mode")]
    InvalidUpdateRecipientMode,

    #[msg("Invalid cancel mode")]
    InvalidCancelMode,

    #[msg("Not permit to do this action")]
    NotPermitToDoThisAction,

    #[msg("Invalid recipient token account")]
    InvalidRecipientTokenAccount,

    #[msg("Invalid creator token account")]
    InvalidCreatorTokenAccount,

    #[msg("Invalid escrow metadata")]
    InvalidEscrowMetadata,

    #[msg("Invalid vesting start time")]
    InvalidVestingStartTime,

    #[msg("Already cancelled")]
    AlreadyCancelled,

    #[msg("Cancelled timestamp is zero")]
    CancelledAtIsZero,

    #[msg("Invalid token program ID")]
    IncorrectTokenProgramId,

    #[msg("Calculate transfer fee failure")]
    TransferFeeCalculationFailure,

    #[msg("Unsupported mint")]
    UnsupportedMint,

    #[msg("Invalid remaining accounts")]
    InvalidRemainingAccountSlice,

    #[msg("Insufficient remaining accounts")]
    InsufficientRemainingAccounts,

    #[msg("Same accounts type is provided more than once")]
    DuplicatedRemainingAccountTypes,

    #[msg("Missing remaining accounts for transfer hook.")]
    NoTransferHookProgram,

    #[msg("Claiming is not finished")]
    ClaimingIsNotFinished,

    #[msg("Invalid merkle proof")]
    InvalidMerkleProof,

    #[msg("Escrow is not cancelled")]
    EscrowNotCancelled,

    #[msg("Amount is zero")]
    AmountIsZero,

    #[msg("Invalid params")]
    InvalidParams,

    #[msg("Loan state does not allow this instruction")]
    WrongLoanState,

    #[msg("Offer has expired")]
    OfferExpired,

    #[msg("Offer nonce does not match")]
    NonceMismatch,

    #[msg("Maturity is after the lock's final unlock")]
    MaturityAfterLockEnd,

    #[msg("Loan is not delinquent")]
    NotDelinquent,

    #[msg("Signer is not the recorded lender")]
    NotLender,

    #[msg("Offer terms are invalid")]
    InvalidOfferTerms,

    #[msg("Mint extension is not supported for a loan lock")]
    UnsupportedMintExtension,

    #[msg("Destination token account is invalid")]
    InvalidDestination,

    #[msg("Vault does not hold the locked amount yet")]
    InsufficientLockedBalance,

    #[msg("This escrow is not a loan lock")]
    LoanNotEnabled,

    #[msg("Loan mint is not the pinned loan currency")]
    InvalidLoanMint,

    #[msg("Escrow loan token account is not empty; sweep it first")]
    EscrowLoanTokenNotEmpty,

    #[msg("Vault already holds funds; the recipient must sign to bind them")]
    MissingRecipientSignature,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pins every public error code (audit r4 S6). Anchor assigns
    /// 6000 + declaration order, and off-chain actors match on these
    /// numbers — the TS e2e asserts NonceMismatch = 6026, and runbooks
    /// decode logs by code. Inserting a variant mid-enum renumbers every
    /// error after it: a silent API break (it happened in ae2240a). New
    /// variants go LAST and extend this table in the same commit.
    /// Exhaustive by construction: a variant added without a pin fails to
    /// compile here, in every feature tier.
    fn pinned(e: &LockerError) -> u32 {
        match e {
            LockerError::MathOverflow => 6000,
            LockerError::FrequencyIsZero => 6001,
            LockerError::InvalidEscrowTokenAddress => 6002,
            LockerError::InvalidUpdateRecipientMode => 6003,
            LockerError::InvalidCancelMode => 6004,
            LockerError::NotPermitToDoThisAction => 6005,
            LockerError::InvalidRecipientTokenAccount => 6006,
            LockerError::InvalidCreatorTokenAccount => 6007,
            LockerError::InvalidEscrowMetadata => 6008,
            LockerError::InvalidVestingStartTime => 6009,
            LockerError::AlreadyCancelled => 6010,
            LockerError::CancelledAtIsZero => 6011,
            LockerError::IncorrectTokenProgramId => 6012,
            LockerError::TransferFeeCalculationFailure => 6013,
            LockerError::UnsupportedMint => 6014,
            LockerError::InvalidRemainingAccountSlice => 6015,
            LockerError::InsufficientRemainingAccounts => 6016,
            LockerError::DuplicatedRemainingAccountTypes => 6017,
            LockerError::NoTransferHookProgram => 6018,
            LockerError::ClaimingIsNotFinished => 6019,
            LockerError::InvalidMerkleProof => 6020,
            LockerError::EscrowNotCancelled => 6021,
            LockerError::AmountIsZero => 6022,
            LockerError::InvalidParams => 6023,
            LockerError::WrongLoanState => 6024,
            LockerError::OfferExpired => 6025,
            LockerError::NonceMismatch => 6026,
            LockerError::MaturityAfterLockEnd => 6027,
            LockerError::NotDelinquent => 6028,
            LockerError::NotLender => 6029,
            LockerError::InvalidOfferTerms => 6030,
            LockerError::UnsupportedMintExtension => 6031,
            LockerError::InvalidDestination => 6032,
            LockerError::InsufficientLockedBalance => 6033,
            LockerError::LoanNotEnabled => 6034,
            LockerError::InvalidLoanMint => 6035,
            LockerError::EscrowLoanTokenNotEmpty => 6036,
            LockerError::MissingRecipientSignature => 6037,
        }
    }

    #[test]
    fn error_codes_are_pinned() {
        let all = [
            LockerError::MathOverflow,
            LockerError::FrequencyIsZero,
            LockerError::InvalidEscrowTokenAddress,
            LockerError::InvalidUpdateRecipientMode,
            LockerError::InvalidCancelMode,
            LockerError::NotPermitToDoThisAction,
            LockerError::InvalidRecipientTokenAccount,
            LockerError::InvalidCreatorTokenAccount,
            LockerError::InvalidEscrowMetadata,
            LockerError::InvalidVestingStartTime,
            LockerError::AlreadyCancelled,
            LockerError::CancelledAtIsZero,
            LockerError::IncorrectTokenProgramId,
            LockerError::TransferFeeCalculationFailure,
            LockerError::UnsupportedMint,
            LockerError::InvalidRemainingAccountSlice,
            LockerError::InsufficientRemainingAccounts,
            LockerError::DuplicatedRemainingAccountTypes,
            LockerError::NoTransferHookProgram,
            LockerError::ClaimingIsNotFinished,
            LockerError::InvalidMerkleProof,
            LockerError::EscrowNotCancelled,
            LockerError::AmountIsZero,
            LockerError::InvalidParams,
            LockerError::WrongLoanState,
            LockerError::OfferExpired,
            LockerError::NonceMismatch,
            LockerError::MaturityAfterLockEnd,
            LockerError::NotDelinquent,
            LockerError::NotLender,
            LockerError::InvalidOfferTerms,
            LockerError::UnsupportedMintExtension,
            LockerError::InvalidDestination,
            LockerError::InsufficientLockedBalance,
            LockerError::LoanNotEnabled,
            LockerError::InvalidLoanMint,
            LockerError::EscrowLoanTokenNotEmpty,
            LockerError::MissingRecipientSignature,
        ];
        assert_eq!(all.len(), 38, "a new variant extends the pin table");
        for err in all {
            let got: u32 = err.into();
            assert_eq!(got, pinned(&err), "{err:?} moved");
        }
    }
}
