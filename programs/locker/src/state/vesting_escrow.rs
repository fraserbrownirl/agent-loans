use num_enum::{IntoPrimitive, TryFromPrimitive};
use static_assertions::const_assert_eq;

use crate::*;

use self::safe_math::SafeMath;

#[derive(Copy, Clone, Debug, PartialEq, Eq, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum UpdateRecipientMode {
    NeitherCreatorOrRecipient, //0
    OnlyCreator,               //1
    OnlyRecipient,             //2
    EitherCreatorAndRecipient, //3
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum CancelMode {
    NeitherCreatorOrRecipient, //0
    OnlyCreator,               //1
    OnlyRecipient,             //2
    EitherCreatorAndRecipient, //3
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum TokenProgramFlag {
    UseSplToken,  //0
    UseToken2022, //1
}

/// Zero is Idle so escrows created by the upstream paths stay Idle and loan-disabled.
#[derive(Copy, Clone, Debug, PartialEq, Eq, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum LoanState {
    Idle = 0,
    Offered = 1,
    Active = 2,
    Defaulted = 3,
    Unfunded = 4,
}

pub const MAX_OFFER_EXPIRY_SECS: i64 = 7 * 24 * 60 * 60;
/// Seven days on a release build. Localnet tests use two seconds so a floor breach does not wait a week.
pub const MIN_FLOOR_CLIFF_SECS: u64 = if cfg!(feature = "localnet") {
    2
} else {
    7 * 24 * 60 * 60
};

#[account(zero_copy)]
#[derive(Default, InitSpace, Debug)]
pub struct Marker {}

#[account(zero_copy)]
#[derive(Default, InitSpace, Debug)]
pub struct VestingEscrow {
    /// recipient address
    pub recipient: Pubkey,
    /// token mint
    pub token_mint: Pubkey,
    /// creator of the escrow
    pub creator: Pubkey,
    /// escrow base key
    pub base: Pubkey,
    /// escrow bump
    pub escrow_bump: u8,
    /// update_recipient_mode
    pub update_recipient_mode: u8,
    /// cancel_mode
    pub cancel_mode: u8,
    /// token program flag
    pub token_program_flag: u8,
    /// padding
    pub padding_0: [u8; 4],
    /// cliff time
    pub cliff_time: u64,
    /// frequency
    pub frequency: u64,
    /// cliff unlock amount
    pub cliff_unlock_amount: u64,
    /// amount per period
    pub amount_per_period: u64,
    /// number of period
    pub number_of_period: u64,
    /// total claimed amount
    pub total_claimed_amount: u64,
    /// vesting start time
    pub vesting_start_time: u64,
    /// cancelled_at
    pub cancelled_at: u64,
    /// 0 Idle, 1 Offered, 2 Active, 3 Defaulted, 4 Unfunded
    pub loan_state: u8,
    /// Set only by open_lock. Upstream escrows stay 0 and cannot take a loan.
    pub loan_enabled: u8,
    /// Share of straight-line repayment that must be met. 0 disables the floor.
    pub floor_bps: u16,
    /// Aligns the following pubkeys and u64s.
    pub padding_loan: [u8; 4],
    /// Signer for publish_offer and withdraw_offer. Fixed at open_lock.
    pub offer_authority: Pubkey,
    /// Recorded at fill.
    pub lender: Pubkey,
    /// Loan-mint base units the lender pays the agent (USDC, 6 decimals).
    pub principal: u64,
    /// Loan-mint base units owed in total.
    pub repay_amount: u64,
    /// Seconds after funding before the floor applies.
    pub floor_cliff_secs: u64,
    /// Loan-mint base units credited so far.
    pub repaid: u64,
    /// Tokens taken by a lender on default.
    pub seized_amount: u64,
    /// Increments on every publish.
    pub offer_nonce: u64,
    /// Unix time the loan must be fully repaid by.
    pub maturity: i64,
    /// Unix time after which the offer cannot be filled.
    pub offer_expiry: i64,
    /// Recorded at fill.
    pub funded_at: i64,
    /// Hard offer bounds fixed at open_lock and committed in the schedule
    /// hash: publish_offer can only publish terms within them, so even a
    /// compromised offer authority cannot impose terms the recipient did
    /// not accept when locking.
    pub max_principal: u64,
    pub min_term_secs: u64,
    pub max_fee_bps: u64,
    pub min_floor_cliff_secs: u64,
    /// Loan currency mint, fixed at open_lock and pinned per build
    /// (canonical USDC on mainnet). Repayments accumulate in the escrow's
    /// associated token account for this mint.
    pub loan_mint: Pubkey,
}

// 200 bytes of upstream fields through cancelled_at, plus 208 bytes of loan fields.
const_assert_eq!(VestingEscrow::INIT_SPACE, 408);

impl VestingEscrow {
    pub fn init(
        &mut self,
        vesting_start_time: u64,
        cliff_time: u64,
        frequency: u64,
        cliff_unlock_amount: u64,
        amount_per_period: u64,
        number_of_period: u64,
        recipient: Pubkey,
        token_mint: Pubkey,
        creator: Pubkey,
        base: Pubkey,
        escrow_bump: u8,
        update_recipient_mode: u8,
        cancel_mode: u8,
        token_program_flag: u8,
    ) {
        self.vesting_start_time = vesting_start_time;
        self.cliff_time = cliff_time;
        self.frequency = frequency;
        self.cliff_unlock_amount = cliff_unlock_amount;
        self.amount_per_period = amount_per_period;
        self.number_of_period = number_of_period;
        self.recipient = recipient;
        self.token_mint = token_mint;
        self.creator = creator;
        self.base = base;
        self.escrow_bump = escrow_bump;
        self.update_recipient_mode = update_recipient_mode;
        self.cancel_mode = cancel_mode;
        self.token_program_flag = token_program_flag;
    }

    pub fn get_max_unlocked_amount(&self, current_ts: u64) -> Result<u64> {
        if current_ts < self.cliff_time {
            return Ok(0);
        }
        if self.frequency == 0 {
            return Ok(self.cliff_unlock_amount);
        }
        let period = current_ts
            .safe_sub(self.cliff_time)?
            .safe_div(self.frequency)?;
        let period = period.min(self.number_of_period);

        let unlocked_amount = self
            .cliff_unlock_amount
            .safe_add(period.safe_mul(self.amount_per_period)?)?;

        Ok(unlocked_amount)
    }

    pub fn total_locked(&self) -> Result<u64> {
        Ok(self
            .cliff_unlock_amount
            .safe_add(self.number_of_period.safe_mul(self.amount_per_period)?)?)
    }

    pub fn final_unlock_time(&self) -> Result<u64> {
        let periods = self.frequency.safe_mul(self.number_of_period)?;
        Ok(self.cliff_time.safe_add(periods)?)
    }

    pub fn get_claimable_amount(&self, current_ts: u64) -> Result<u64> {
        let max_unlocked_amount = self.get_max_unlocked_amount(current_ts)?;
        let seized_cap = self.total_locked()?.safe_sub(self.seized_amount)?;
        let unlocked = max_unlocked_amount.min(seized_cap);
        let claimable_amount = unlocked.safe_sub(self.total_claimed_amount)?;
        Ok(claimable_amount)
    }

    pub fn is_loan_enabled(&self) -> bool {
        self.loan_enabled == 1
    }

    pub fn loan_state(&self) -> Result<LoanState> {
        LoanState::try_from(self.loan_state).map_err(|_| error!(LockerError::WrongLoanState))
    }

    pub fn require_loan_state(&self, expected: LoanState) -> Result<()> {
        require!(self.loan_state()? == expected, LockerError::WrongLoanState);
        Ok(())
    }

    pub fn clear_loan_terms(&mut self) {
        self.principal = 0;
        self.repay_amount = 0;
        self.maturity = 0;
        self.offer_expiry = 0;
        self.floor_bps = 0;
        self.floor_cliff_secs = 0;
        self.lender = Pubkey::default();
        self.funded_at = 0;
        self.repaid = 0;
    }

    /// True when the repayment pace is behind the floor. `now` and `funded_at` are unix seconds.
    pub fn is_behind_floor(&self, now: i64) -> Result<bool> {
        if self.floor_bps == 0 {
            return Ok(false);
        }
        let floor_starts = self
            .funded_at
            .checked_add(self.floor_cliff_secs as i64)
            .ok_or(LockerError::MathOverflow)?;
        if now < floor_starts {
            return Ok(false);
        }
        let term = self
            .maturity
            .checked_sub(self.funded_at)
            .ok_or(LockerError::MathOverflow)?;
        if term <= 0 {
            return Ok(false);
        }
        let elapsed = now
            .checked_sub(self.funded_at)
            .ok_or(LockerError::MathOverflow)?
            .min(term) as u128;
        let left = (self.repaid as u128)
            .safe_mul(10_000)?
            .safe_mul(term as u128)?;
        let right = (self.floor_bps as u128)
            .safe_mul(self.repay_amount as u128)?
            .safe_mul(elapsed)?;
        Ok(left < right)
    }

    pub fn enforce_claim(&self, recipient_is_signer: bool, destination_owner: Pubkey, recipient: Pubkey) -> Result<()> {
        if self.is_loan_enabled() {
            let state = self.loan_state()?;
            require!(
                state == LoanState::Idle || state == LoanState::Defaulted,
                LockerError::WrongLoanState
            );
            require!(destination_owner == recipient, LockerError::InvalidDestination);
        } else {
            require!(recipient_is_signer, LockerError::NotPermitToDoThisAction);
        }
        Ok(())
    }

    pub fn seizure_amount(&self) -> Result<u64> {
        let remaining = self
            .total_locked()?
            .safe_sub(self.total_claimed_amount)?
            .safe_sub(self.seized_amount)?;
        let unpaid = self.repay_amount.safe_sub(self.repaid)?;
        if self.repay_amount == 0 || unpaid == 0 || remaining == 0 {
            return Ok(0);
        }
        let seized = (remaining as u128)
            .safe_mul(unpaid as u128)?
            .safe_div(self.repay_amount as u128)?;
        Ok(seized as u64)
    }

    pub fn accumulate_claimed_amount(&mut self, claimed_amount: u64) -> Result<()> {
        self.total_claimed_amount = self.total_claimed_amount.safe_add(claimed_amount)?;
        Ok(())
    }

    /// Every claim entry point funnels through here so the loan-state gate
    /// and destination-owner check cannot be skipped by a parallel handler.
    pub fn claim(&mut self, max_amount: u64, recipient_is_signer: bool, destination_owner: Pubkey, recipient: Pubkey) -> Result<u64> {
        self.enforce_claim(recipient_is_signer, destination_owner, recipient)?;
        let current_ts = Clock::get()?.unix_timestamp as u64;
        let claimable_amount = self.get_claimable_amount(current_ts)?;

        let amount = claimable_amount.min(max_amount);
        self.accumulate_claimed_amount(amount)?;

        Ok(amount)
    }

    pub fn update_recipient(&mut self, new_recipient: Pubkey) {
        self.recipient = new_recipient;
    }

    pub fn validate_cancel_actor(&self, signer: Pubkey) -> Result<()> {
        require!(
            self.cancel_mode & self.signer_flag(signer) > 0,
            LockerError::NotPermitToDoThisAction
        );

        Ok(())
    }

    pub fn validate_update_actor(&self, signer: Pubkey) -> Result<()> {
        require!(
            self.update_recipient_mode & self.signer_flag(signer) > 0,
            LockerError::NotPermitToDoThisAction
        );

        Ok(())
    }

    fn signer_flag(&self, signer: Pubkey) -> u8 {
        if signer == self.creator && signer == self.recipient {
            0x3
        } else if signer == self.creator {
            0x1
        } else if signer == self.recipient {
            0x2
        } else {
            0x0
        }
    }

    /// Terminal condition for closing a loan lock: the recipient has claimed
    /// everything a seizure leaves them, i.e. claimed == total - seized.
    /// With no seizure this reduces to the upstream full-claim condition.
    pub fn is_claimed_terminal_amount(&self) -> Result<bool> {
        let terminal = self.total_locked()?.safe_sub(self.seized_amount)?;
        Ok(self.total_claimed_amount == terminal)
    }

    pub fn is_claimed_full_amount(&self) -> Result<bool> {
        let max_amount = self
            .cliff_unlock_amount
            .safe_add(self.number_of_period.safe_mul(self.amount_per_period)?)?;
        Ok(self.total_claimed_amount == max_amount)
    }
}

#[cfg(test)]
mod escrow_test {
    use proptest::proptest;

    use super::*;

    proptest! {
    #[test]
    fn test_get_max_unlocked_amount(
        cliff_time in 1..=u64::MAX/2,
        frequency in 1..2592000u64,
        number_of_period in 0..10000u64,
        cliff_unlock_amount in 0..u64::MAX / 100,
        amount_per_period in 0..u64::MAX / 10000,
    ) {
        let mut escrow = VestingEscrow::default();
        escrow.cliff_time = cliff_time;
        escrow.frequency = frequency;
        escrow.number_of_period = number_of_period;
        escrow.cliff_unlock_amount = cliff_unlock_amount;
        escrow.amount_per_period = amount_per_period;

        let unlocked_amount = escrow.get_max_unlocked_amount(cliff_time - 1).unwrap();
        assert_eq!(unlocked_amount, 0);

        let unlocked_amount = escrow.get_max_unlocked_amount(cliff_time).unwrap();
        assert_eq!(unlocked_amount, cliff_unlock_amount);

        let unlocked_amount = escrow
            .get_max_unlocked_amount(cliff_time + frequency * 1)
            .unwrap();
        // The code clamps period to number_of_period; the expectation must
        // clamp identically or degenerate schedules (number_of_period = 0)
        // fail spuriously.
        assert_eq!(
            unlocked_amount,
            cliff_unlock_amount + amount_per_period * number_of_period.min(1)
        );

        let unlocked_amount = escrow
            .get_max_unlocked_amount(cliff_time + frequency * number_of_period - 1)
            .unwrap();
        if number_of_period == 0 {
            assert_eq!(
                unlocked_amount,
                0
            );
        } else {
            assert_eq!(unlocked_amount, cliff_unlock_amount+ amount_per_period * (number_of_period-1));
        }

        let unlocked_amount = escrow
            .get_max_unlocked_amount(cliff_time + frequency * number_of_period)
            .unwrap();
        assert_eq!(
            unlocked_amount,
            cliff_unlock_amount + amount_per_period * number_of_period
        );

        let unlocked_amount = escrow
            .get_max_unlocked_amount(cliff_time + frequency * number_of_period + 1)
            .unwrap();
        assert_eq!(
            unlocked_amount,
            cliff_unlock_amount + amount_per_period * number_of_period
        );
        }
    }

    #[test]
    fn seizure_rounds_down_by_at_most_one() {
        let mut escrow = VestingEscrow::default();
        escrow.cliff_unlock_amount = 1_200_000;
        escrow.amount_per_period = 0;
        escrow.number_of_period = 0;
        escrow.repay_amount = 33;
        escrow.repaid = 5;
        let seized = escrow.seizure_amount().unwrap();
        let numer = 1_200_000u128 * 28;
        assert_eq!(seized as u128, numer / 33);
        assert_eq!(seized, 1_018_181);
        assert_eq!(1_200_000 - seized, 181_819);
        assert!(numer % 33 < 33);
        assert!(escrow.total_claimed_amount + seized <= escrow.total_locked().unwrap());
    }

    #[test]
    fn seizure_keeps_the_agent_ahead_by_at_most_one_unit() {
        for unpaid in 1..50u64 {
            let mut escrow = VestingEscrow::default();
            escrow.cliff_unlock_amount = 1_000_003;
            escrow.repay_amount = 50;
            escrow.repaid = 50 - unpaid;
            let seized = escrow.seizure_amount().unwrap();
            let numer = 1_000_003u128 * unpaid as u128;
            assert_eq!(seized as u128, numer / 50);
            let ceiling = numer.div_ceil(50);
            assert!(ceiling - seized as u128 <= 1);
            assert!(escrow.total_claimed_amount + seized <= escrow.total_locked().unwrap());
        }
    }

    #[test]
    fn floor_matches_the_worked_example() {
        let mut escrow = VestingEscrow::default();
        escrow.repay_amount = 33_000_000;
        escrow.floor_bps = 5_000;
        escrow.floor_cliff_secs = 7 * 24 * 60 * 60;
        escrow.funded_at = 0;
        escrow.maturity = 60 * 24 * 60 * 60;
        escrow.repaid = 5_000_000;
        let day_30 = 30 * 24 * 60 * 60;
        assert!(escrow.is_behind_floor(day_30).unwrap());
        escrow.repaid = 8_250_000;
        assert!(!escrow.is_behind_floor(day_30).unwrap());
        assert!(!escrow.is_behind_floor(5 * 24 * 60 * 60).unwrap());
    }

    #[test]
    fn claim_gate_allows_only_idle_and_defaulted_for_loan_locks() {
        let recipient = Pubkey::new_unique();
        for state in [
            LoanState::Unfunded,
            LoanState::Idle,
            LoanState::Offered,
            LoanState::Active,
            LoanState::Defaulted,
        ] {
            let mut escrow = VestingEscrow::default();
            escrow.loan_enabled = 1;
            escrow.loan_state = state as u8;
            let ok = escrow.enforce_claim(true, recipient, recipient).is_ok();
            assert_eq!(
                ok,
                matches!(state, LoanState::Idle | LoanState::Defaulted),
                "state {state:?}"
            );
        }
    }

    #[test]
    fn claim_gate_for_loan_locks_checks_destination_not_signature() {
        let recipient = Pubkey::new_unique();
        let other = Pubkey::new_unique();
        let mut escrow = VestingEscrow::default();
        escrow.loan_enabled = 1;
        escrow.loan_state = LoanState::Idle as u8;
        // destination must be owned by the recipient
        assert!(escrow.enforce_claim(true, other, recipient).is_err());
        // a loan lock claim is permissionless: no recipient signature needed
        assert!(escrow.enforce_claim(false, recipient, recipient).is_ok());
    }

    #[test]
    fn claim_gate_requires_recipient_signature_for_non_loan_locks() {
        let recipient = Pubkey::new_unique();
        let escrow = VestingEscrow::default(); // loan_enabled == 0
        assert!(escrow.enforce_claim(false, recipient, recipient).is_err());
        assert!(escrow.enforce_claim(true, recipient, recipient).is_ok());
    }
}
