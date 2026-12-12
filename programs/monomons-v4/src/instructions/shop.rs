//! MONO and shard sinks: cosmetics, and the season vault paid out by rank.
use anchor_lang::prelude::*;
use anchor_spl::token::{self, Burn, Mint, Token, TokenAccount, Transfer};

use super::bps_of;
use crate::errors::MonomonsError;
use crate::ranked::{standings, SEASON_GRACE};
use crate::state::{Config, Cosmetic, Leaderboard, Player, Season, Wardrobe, RANK_BPS};

#[derive(Accounts)]
#[instruction(id: u8)]
pub struct CreateCosmetic<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump, has_one = admin @ MonomonsError::NotAdmin)]
    pub config: Box<Account<'info, Config>>,
    #[account(init, payer = admin, space = 8 + Cosmetic::INIT_SPACE, seeds = [b"cosmetic".as_ref(), &[id]], bump)]
    pub cosmetic: Box<Account<'info, Cosmetic>>,
    pub system_program: Program<'info, System>,
}

pub fn create_cosmetic(ctx: Context<CreateCosmetic>, id: u8, price_mono: u64, price_shards: u64) -> Result<()> {
    ctx.accounts.cosmetic.set_inner(Cosmetic { id, price_mono, price_shards, bump: ctx.bumps.cosmetic });
    Ok(())
}

#[derive(Accounts)]
pub struct BuyCosmetic<'info> {
    #[account(mut)]
    pub player: Signer<'info>,
    #[account(seeds = [b"cosmetic".as_ref(), &[cosmetic.id]], bump = cosmetic.bump)]
    pub cosmetic: Box<Account<'info, Cosmetic>>,
    #[account(mut, seeds = [b"player", player.key().as_ref()], bump = player_record.bump)]
    pub player_record: Box<Account<'info, Player>>,
    #[account(
        init_if_needed,
        payer = player,
        space = 8 + Wardrobe::INIT_SPACE,
        seeds = [b"cosmetics", player.key().as_ref()],
        bump
    )]
    pub wardrobe: Box<Account<'info, Wardrobe>>,
    #[account(mut, seeds = [b"mono_mint"], bump)]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(mut, token::mint = mono_mint, token::authority = player)]
    pub player_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

/// Burns `price_mono` MONO, or spends `price_shards` shards when `with_shards`, and marks the cosmetic owned.
pub fn buy_cosmetic(ctx: Context<BuyCosmetic>, with_shards: bool) -> Result<()> {
    let a = ctx.accounts;
    let id = a.cosmetic.id as usize;
    let (byte, bit) = (id / 8, 1u8 << (id % 8));
    require!(a.wardrobe.owned[byte] & bit == 0, MonomonsError::AlreadyOwned);
    a.wardrobe.bump = ctx.bumps.wardrobe;
    if with_shards {
        let price = a.cosmetic.price_shards;
        require!(price > 0, MonomonsError::NotForSale);
        a.player_record.shards = a.player_record.shards.checked_sub(price).ok_or(MonomonsError::NotEnoughShards)?;
    } else {
        let price = a.cosmetic.price_mono;
        require!(price > 0, MonomonsError::NotForSale);
        require!(a.player_mono.amount >= price, MonomonsError::NotEnoughMono);
        let accounts = Burn {
            mint: a.mono_mint.to_account_info(),
            from: a.player_mono.to_account_info(),
            authority: a.player.to_account_info(),
        };
        token::burn(CpiContext::new(a.token_program.key(), accounts), price)?;
    }
    a.wardrobe.owned[byte] |= bit;
    Ok(())
}

#[derive(Accounts)]
pub struct PaySeasonRewards<'info> {
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [b"season", season.id.to_le_bytes().as_ref()], bump = season.bump)]
    pub season: Box<Account<'info, Season>>,
    #[account(seeds = [b"leaderboard", season.id.to_le_bytes().as_ref()], bump = leaderboard.bump)]
    pub leaderboard: Box<Account<'info, Leaderboard>>,
    /// CHECK: the next season, read if it exists.
    #[account(seeds = [b"season", season.id.wrapping_add(1).to_le_bytes().as_ref()], bump)]
    pub next_season: UncheckedAccount<'info>,
    #[account(mut, seeds = [b"season_vault"], bump)]
    pub season_vault: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
}

/// Anyone, once, after the season and its grace end, and only until the next season ends: an older
/// unpaid season's share stays in the vault for the next one, so no season pays out of a later
/// season's fees twice. Pays rank `i` of `ranked::standings` at `end_ts` `RANK_BPS[i]` of the season
/// vault, never anything based on volume. Remaining accounts: the MONO token accounts of the top
/// min(10, rows) players, in that rank order.
pub fn pay_season_rewards<'info>(ctx: Context<'info, PaySeasonRewards<'info>>) -> Result<()> {
    let a = ctx.accounts;
    require!(!a.season.paid, MonomonsError::AlreadyPaid);
    let now = Clock::get()?.unix_timestamp;
    let end = a.season.end_ts.checked_add(SEASON_GRACE).ok_or(ProgramError::ArithmeticOverflow)?;
    require!(now > end, MonomonsError::SeasonNotOver);
    if a.next_season.owner == &crate::ID {
        let next = Season::try_deserialize(&mut &a.next_season.try_borrow_data()?[..])?;
        require!(now < next.end_ts, MonomonsError::SeasonExpired);
    }
    let mut rows = standings(&a.leaderboard.rows, a.season.end_ts);
    rows.truncate(RANK_BPS.len());
    require!(ctx.remaining_accounts.len() == rows.len(), MonomonsError::WrongRewardAccount);
    let pool = a.season_vault.amount;
    let mint = a.season_vault.mint;
    for ((row, info), bps) in rows.iter().zip(ctx.remaining_accounts).zip(RANK_BPS) {
        let to: Account<TokenAccount> = Account::try_from(info).map_err(|_| MonomonsError::WrongRewardAccount)?;
        require!(to.owner == row.0 && to.mint == mint, MonomonsError::WrongRewardAccount);
        let amount = bps_of(pool, bps)?;
        if amount == 0 {
            continue;
        }
        let accounts = Transfer { from: a.season_vault.to_account_info(), to: info.clone(), authority: a.config.to_account_info() };
        token::transfer(
            CpiContext::new_with_signer(a.token_program.key(), accounts, &[&[b"config", &[a.config.bump]]]),
            amount,
        )?;
    }
    a.season.paid = true;
    Ok(())
}
