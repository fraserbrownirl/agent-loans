use crate::*;

/// Session authentication is only meaningful on clusters where the real
/// session-manager program is deployed at SESSION_MANAGER_ID (Fogo
/// testnet/mainnet, and localnet tests via the mock). On Solana clusters
/// the address is undeployed, so a "session" account's bytes are forgeable
/// and prove nothing. Rather than relying on per-cluster memory, Solana
/// builds compile the extraction out entirely: every session path fails
/// closed and only direct signatures authenticate.
#[cfg(any(feature = "localnet", feature = "fogo-sessions"))]
pub fn extract_session_user(account: &AccountInfo, program_id: &Pubkey) -> Result<Pubkey> {
    fogo_sessions_sdk::session::Session::extract_user_from_signer_or_session(account, program_id)
        .map_err(|_| LockerError::InvalidSession.into())
}

#[cfg(not(any(feature = "localnet", feature = "fogo-sessions")))]
pub fn extract_session_user(_account: &AccountInfo, _program_id: &Pubkey) -> Result<Pubkey> {
    err!(LockerError::SessionsNotSupported)
}

/// Runs only in Solana-configuration test builds (`cargo test` with neither
/// `localnet` nor `fogo-sessions`); the localnet gate exercises the enabled
/// variant end to end via the mock session manager.
#[cfg(all(test, not(any(feature = "localnet", feature = "fogo-sessions"))))]
mod tests {
    use super::*;

    #[test]
    fn sessions_fail_closed_on_solana_builds() {
        let key = Pubkey::new_unique();
        let owner = Pubkey::new_unique();
        let mut lamports = 0u64;
        let mut data = [];
        let account = AccountInfo::new(
            &key,
            false,
            false,
            &mut lamports,
            &mut data,
            &owner,
            false,
            0,
        );
        let err = extract_session_user(&account, &Pubkey::new_unique()).unwrap_err();
        assert_eq!(err, LockerError::SessionsNotSupported.into());
    }
}
