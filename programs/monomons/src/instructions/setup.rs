use anchor_lang::prelude::*;
use anchor_spl::token::{Mint, Token, TokenAccount};

use crate::constants::{MAX_FEE_BPS, MONO_DECIMALS};
use crate::errors::MonomonsError;
use crate::state::{Banner, Config, Enemy, Stats, Tier, TierConfig};

/// `init_if_needed` so a second call reaches the handler and fails with `AlreadyInitialized`.
#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(
        init_if_needed,
        payer = admin,
        space = 8 + Config::INIT_SPACE,
        seeds = [b"config"],
        bump
    )]
    pub config: Box<Account<'info, Config>>,
    #[account(
        init_if_needed,
        payer = admin,
        seeds = [b"mono_mint"],
        bump,
        mint::decimals = MONO_DECIMALS,
        mint::authority = config
    )]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(
        init_if_needed,
        payer = admin,
        seeds = [b"arena_vault"],
        bump,
        token::mint = mono_mint,
        token::authority = config
    )]
    pub arena_vault: Box<Account<'info, TokenAccount>>,
    pub usdc_mint: Box<Account<'info, Mint>>,
    #[account(token::mint = usdc_mint)]
    pub treasury: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

pub fn initialize(
    mut ctx: Context<Initialize>,
    mono_price: u64,
    starter_grant: u64,
    resale_fee_bps: u16,
    battle_fee_bps: u16,
    turn_timeout_slots: u64,
) -> Result<()> {
    let a = &mut ctx.accounts;
    require!(a.config.admin == Pubkey::default(), MonomonsError::AlreadyInitialized);
    require!(
        resale_fee_bps <= MAX_FEE_BPS && battle_fee_bps <= MAX_FEE_BPS,
        MonomonsError::FeeTooHigh
    );
    a.config.set_inner(Config {
        admin: a.admin.key(),
        treasury: a.treasury.key(),
        usdc_mint: a.usdc_mint.key(),
        mono_price,
        starter_grant,
        resale_fee_bps,
        battle_fee_bps,
        turn_timeout_slots,
        bump: ctx.bumps.config,
    });
    Ok(())
}

#[derive(Accounts)]
#[instruction(banner_id: u64)]
pub struct CreateBanner<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump, has_one = admin @ MonomonsError::NotAdmin)]
    pub config: Account<'info, Config>,
    #[account(
        init,
        payer = admin,
        space = 8 + Banner::INIT_SPACE,
        seeds = [b"banner", banner_id.to_le_bytes().as_ref()],
        bump
    )]
    pub banner: Account<'info, Banner>,
    pub system_program: Program<'info, System>,
}

/// `tiers` is odds in bps and supply for Common, Rare, Epic, Legendary.
pub fn create_banner(
    ctx: Context<CreateBanner>,
    banner_id: u64,
    price: u64,
    tiers: [TierConfig; 4],
) -> Result<()> {
    let odds: u32 = tiers.iter().map(|t| t.odds_bps as u32).sum();
    require!(odds == crate::constants::BPS as u32, MonomonsError::BadOdds);
    let total_supply = tiers
        .iter()
        .try_fold(0u32, |sum, t| sum.checked_add(t.supply))
        .ok_or(ProgramError::ArithmeticOverflow)?;
    ctx.accounts.banner.set_inner(Banner {
        banner_id,
        price,
        tiers: tiers.map(|t| Tier { odds_bps: t.odds_bps, supply: t.supply, minted: 0 }),
        total_supply,
        pending: 0,
        bump: ctx.bumps.banner,
    });
    Ok(())
}

#[derive(Accounts)]
#[instruction(enemy_id: u64)]
pub struct CreateEnemy<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump, has_one = admin @ MonomonsError::NotAdmin)]
    pub config: Account<'info, Config>,
    #[account(
        init,
        payer = admin,
        space = 8 + Enemy::INIT_SPACE,
        seeds = [b"enemy", enemy_id.to_le_bytes().as_ref()],
        bump
    )]
    pub enemy: Account<'info, Enemy>,
    pub system_program: Program<'info, System>,
}

pub fn create_enemy(
    ctx: Context<CreateEnemy>,
    enemy_id: u64,
    stats: Stats,
    reward_bps: u16,
    min_wager: u64,
    max_wager: u64,
    max_tier: u8,
) -> Result<()> {
    require!(0 < min_wager && min_wager <= max_wager, MonomonsError::WagerOutOfRange);
    require!((max_tier as usize) < crate::constants::STAT_RANGES.len(), MonomonsError::BadTier);
    ctx.accounts.enemy.set_inner(Enemy {
        enemy_id,
        stats,
        reward_bps,
        min_wager,
        max_wager,
        max_tier,
        bump: ctx.bumps.enemy,
    });
    Ok(())
}
