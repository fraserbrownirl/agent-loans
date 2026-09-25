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

    #[msg("Invalid session or signer")]
    InvalidSession,

    #[msg("Session auth is not supported by this build")]
    SessionsNotSupported,

    #[msg("Token account not owned by session user")]
    InvalidTokenOwner,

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
