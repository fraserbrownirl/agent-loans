//! Mock fogo session manager for localnet tests.
//!
//! Loaded at the real session-manager address via Anchor.toml test genesis.
//! One instruction: overwrite the first account's data with the instruction
//! data. The account must be owned by this program, which is what makes
//! `is_session` recognize it as a session account. Tests create the account
//! with a system create (owner = session manager id), then call this to
//! write the session body.

use solana_program::{
    account_info::AccountInfo, entrypoint, entrypoint::ProgramResult,
    program_error::ProgramError, pubkey::Pubkey,
};

entrypoint!(process_instruction);

pub fn process_instruction(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    instruction_data: &[u8],
) -> ProgramResult {
    let target = accounts.first().ok_or(ProgramError::NotEnoughAccountKeys)?;
    if target.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }
    let mut data = target.data.borrow_mut();
    if data.len() < instruction_data.len() {
        return Err(ProgramError::AccountDataTooSmall);
    }
    data[..instruction_data.len()].copy_from_slice(instruction_data);
    Ok(())
}
