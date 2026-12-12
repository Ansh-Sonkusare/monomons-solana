pub mod arena_match;
pub mod ascend;
pub mod battle;
pub mod market;
pub mod pull;
pub mod ranked;
pub mod setup;
pub mod wallet;

pub use arena_match::*;
pub use ascend::*;
pub use battle::*;
pub use market::*;
pub use pull::*;
pub use ranked::*;
pub use setup::*;
pub use wallet::*;

use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, Transfer};

use crate::state::Config;

/// Moves `amount` out of a token account owned by the config PDA.
pub fn transfer_from_config<'info>(
    token_program: &Program<'info, Token>,
    config: &Account<'info, Config>,
    from: AccountInfo<'info>,
    to: AccountInfo<'info>,
    amount: u64,
) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    let accounts = Transfer { from, to, authority: config.to_account_info() };
    token::transfer(
        CpiContext::new_with_signer(token_program.key(), accounts, &[&[b"config", &[config.bump]]]),
        amount,
    )
}

/// The 30-day period `now` falls in.
pub fn period(now: i64) -> Result<u32> {
    Ok(u32::try_from(now / crate::constants::MONTH).map_err(|_| ProgramError::ArithmeticOverflow)?)
}

/// `a * bps / 10_000`, rounded down.
pub fn bps_of(a: u64, bps: u16) -> Result<u64> {
    let v = (a as u128)
        .checked_mul(bps as u128)
        .ok_or(ProgramError::ArithmeticOverflow)?
        / crate::constants::BPS as u128;
    Ok(u64::try_from(v).map_err(|_| ProgramError::ArithmeticOverflow)?)
}
