pub mod arena_match;
pub mod ascend;
pub mod battle;
pub mod market;
pub mod pull;
pub mod ranked;
pub mod setup;
pub mod shop;
pub mod username;
pub mod wallet;

pub use arena_match::*;
pub use ascend::*;
pub use battle::*;
pub use market::*;
pub use pull::*;
pub use ranked::*;
pub use setup::*;
pub use shop::*;
pub use username::*;
pub use wallet::*;

use anchor_lang::prelude::*;
use anchor_spl::token::{self, Burn, CloseAccount, Mint, Token, TokenAccount, Transfer};

use crate::constants::RAKE_BURN_BPS;
use crate::errors::MonomonsError;
use crate::state::Config;

/// A staked game's MONO: its escrow (owned by the config PDA), the mint the rake burns from, the season
/// vault that takes the rest of the rake, and who gets the escrow's rent back.
pub struct Pot<'a, 'info> {
    pub config: &'a Account<'info, Config>,
    pub escrow: &'a Account<'info, TokenAccount>,
    pub mono_mint: &'a Account<'info, Mint>,
    pub season_vault: &'a Account<'info, TokenAccount>,
    pub token_program: &'a Program<'info, Token>,
    pub rent_to: AccountInfo<'info>,
}

impl<'a, 'info> Pot<'a, 'info> {
    fn signer(&self) -> [&[u8]; 2] {
        [b"config", std::slice::from_ref(&self.config.bump)]
    }

    pub fn pay(&self, to: AccountInfo<'info>, amount: u64) -> Result<()> {
        if amount == 0 {
            return Ok(());
        }
        let accounts = Transfer { from: self.escrow.to_account_info(), to, authority: self.config.to_account_info() };
        token::transfer(CpiContext::new_with_signer(self.token_program.key(), accounts, &[&self.signer()]), amount)
    }

    /// The winner takes both stakes less the table's rake. 60% of the rake is burned, 40% goes to the
    /// season vault. Returns the payout.
    pub fn settle(&self, stake: u64, winner_mono: AccountInfo<'info>) -> Result<u64> {
        let rake = self.config.rake(stake).ok_or(MonomonsError::NotATableStake)?;
        let pot = stake.checked_mul(2).ok_or(ProgramError::ArithmeticOverflow)?;
        let payout = pot.checked_sub(rake).ok_or(ProgramError::ArithmeticOverflow)?;
        let burn = bps_of(rake, RAKE_BURN_BPS)?;
        self.pay(winner_mono, payout)?;
        self.pay(self.season_vault.to_account_info(), rake - burn)?;
        if burn > 0 {
            let accounts = Burn {
                mint: self.mono_mint.to_account_info(),
                from: self.escrow.to_account_info(),
                authority: self.config.to_account_info(),
            };
            token::burn(CpiContext::new_with_signer(self.token_program.key(), accounts, &[&self.signer()]), burn)?;
        }
        Ok(payout)
    }

    /// Sweeps whatever MONO is left (anyone can send tokens to the escrow) to the season vault, then closes it.
    pub fn close(&self) -> Result<()> {
        let left = token::accessor::amount(&self.escrow.to_account_info())?;
        self.pay(self.season_vault.to_account_info(), left)?;
        let accounts = CloseAccount {
            account: self.escrow.to_account_info(),
            destination: self.rent_to.clone(),
            authority: self.config.to_account_info(),
        };
        token::close_account(CpiContext::new_with_signer(self.token_program.key(), accounts, &[&self.signer()]))
    }
}

/// Moves `amount` of the player's MONO into a game's escrow.
pub fn escrow_stake<'info>(
    token_program: &Program<'info, Token>,
    player: AccountInfo<'info>,
    from: &Account<'info, TokenAccount>,
    escrow: AccountInfo<'info>,
    amount: u64,
) -> Result<()> {
    require!(from.amount >= amount, MonomonsError::NotEnoughMono);
    let accounts = Transfer { from: from.to_account_info(), to: escrow, authority: player };
    token::transfer(CpiContext::new(token_program.key(), accounts), amount)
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
