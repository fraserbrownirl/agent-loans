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
    ///
    /// One list drives both the exhaustive match and the asserted set
    /// (audit r5, S6 residual): a variant added without a pin fails to
    /// compile (non-exhaustive match — red-probed with a mid-enum probe
    /// variant, E0004), and a variant pinned in the match but missing
    /// from the iterated set is impossible — both come from the same
    /// macro list, in every feature tier.
    macro_rules! pin_table {
        ($($variant:ident => $code:expr),* $(,)?) => {
            fn pinned(e: &LockerError) -> u32 {
                match e {
                    $(LockerError::$variant => $code,)*
                }
            }
            fn all() -> Vec<LockerError> {
                vec![$(LockerError::$variant),*]
            }
        };
    }

    pin_table! {
        MathOverflow => 6000,
        FrequencyIsZero => 6001,
        InvalidEscrowTokenAddress => 6002,
        InvalidUpdateRecipientMode => 6003,
        InvalidCancelMode => 6004,
        NotPermitToDoThisAction => 6005,
        InvalidRecipientTokenAccount => 6006,
        InvalidCreatorTokenAccount => 6007,
        InvalidEscrowMetadata => 6008,
        InvalidVestingStartTime => 6009,
        AlreadyCancelled => 6010,
        CancelledAtIsZero => 6011,
        IncorrectTokenProgramId => 6012,
        TransferFeeCalculationFailure => 6013,
        UnsupportedMint => 6014,
        InvalidRemainingAccountSlice => 6015,
        InsufficientRemainingAccounts => 6016,
        DuplicatedRemainingAccountTypes => 6017,
        NoTransferHookProgram => 6018,
        ClaimingIsNotFinished => 6019,
        InvalidMerkleProof => 6020,
        EscrowNotCancelled => 6021,
        AmountIsZero => 6022,
        InvalidParams => 6023,
        WrongLoanState => 6024,
        OfferExpired => 6025,
        NonceMismatch => 6026,
        MaturityAfterLockEnd => 6027,
        NotDelinquent => 6028,
        NotLender => 6029,
        InvalidOfferTerms => 6030,
        UnsupportedMintExtension => 6031,
        InvalidDestination => 6032,
        InsufficientLockedBalance => 6033,
        LoanNotEnabled => 6034,
        InvalidLoanMint => 6035,
        EscrowLoanTokenNotEmpty => 6036,
        MissingRecipientSignature => 6037,
    }

    #[test]
    fn error_codes_are_pinned() {
        for err in all() {
            let got: u32 = err.into();
            assert_eq!(got, pinned(&err), "{err:?} moved");
        }
    }
}
