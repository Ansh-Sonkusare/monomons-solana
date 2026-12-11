use anchor_lang::prelude::*;
use anchor_spl::associated_token::AssociatedToken;
use anchor_spl::token::{Mint, Token, TokenAccount};

use crate::constants::{MAX_FEE_BPS, MONO_DECIMALS};
use crate::errors::MonomonsError;
use crate::state::{Banner, BannerInput, Config, Enemy, HeroDef, HeroInput, RandomnessSource};
use crate::types::{HeroSlot, Rarity, MAX_SLOTS};
use crate::validate::{validate_constellations, validate_hero};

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
    /// Receives the marketplace fee in MONO.
    #[account(
        init_if_needed,
        payer = admin,
        associated_token::mint = mono_mint,
        associated_token::authority = admin
    )]
    pub admin_mono: Box<Account<'info, TokenAccount>>,
    pub usdc_mint: Box<Account<'info, Mint>>,
    #[account(token::mint = usdc_mint)]
    pub treasury: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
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
        loaners: None,
        bump: ctx.bumps.config,
        randomness_source: RandomnessSource::Switchboard,
    });
    Ok(())
}

#[derive(Accounts)]
#[instruction(hero_id: u16)]
pub struct CreateHero<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump, has_one = admin @ MonomonsError::NotAdmin)]
    pub config: Account<'info, Config>,
    #[account(
        init,
        payer = admin,
        space = 8 + HeroDef::INIT_SPACE,
        seeds = [b"hero", hero_id.to_le_bytes().as_ref()],
        bump
    )]
    pub hero: Account<'info, HeroDef>,
    pub system_program: Program<'info, System>,
}

pub fn create_hero(ctx: Context<CreateHero>, hero_id: u16, def: HeroInput) -> Result<()> {
    validate_hero(def.rarity, &def.stats, &def.kit)?;
    validate_constellations(&def.stats, &def.kit, &def.constellations)?;
    ctx.accounts.hero.set_inner(HeroDef {
        hero_id,
        rarity: def.rarity,
        stats: def.stats,
        kit: def.kit,
        constellations: def.constellations,
        locked: false,
        bump: ctx.bumps.hero,
        element: def.element,
    });
    Ok(())
}

/// Every HeroDef is passed as a writable remaining account, in slot order.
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

/// Loads the HeroDef behind `info` and checks it is the PDA for `hero_id`.
pub(crate) fn hero_at<'info>(info: &'info AccountInfo<'info>, hero_id: u16) -> Result<Account<'info, HeroDef>> {
    let hero: Account<HeroDef> = Account::try_from(info).map_err(|_| MonomonsError::WrongHeroDef)?;
    let pda = Pubkey::create_program_address(&[b"hero", &hero_id.to_le_bytes(), &[hero.bump]], &crate::ID)
        .map_err(|_| MonomonsError::WrongHeroDef)?;
    require!(hero.hero_id == hero_id && pda == *info.key, MonomonsError::WrongHeroDef);
    Ok(hero)
}

pub fn create_banner<'info>(
    ctx: Context<'info, CreateBanner<'info>>,
    banner_id: u64,
    input: BannerInput,
) -> Result<()> {
    let n = input.slots.len();
    require!(input.start_ts < input.end_ts, MonomonsError::BadWindow);
    require!(
        (1..=MAX_SLOTS).contains(&n) && ctx.remaining_accounts.len() == n,
        MonomonsError::BadRoster
    );

    let mut slots = [HeroSlot::default(); MAX_SLOTS];
    let mut has = [false; 3];
    for (i, input_slot) in input.slots.iter().enumerate() {
        let id = input_slot.hero_id;
        require!(
            input_slot.supply > 0 && !input.slots[..i].iter().any(|s| s.hero_id == id),
            MonomonsError::BadRoster
        );
        require!(ctx.remaining_accounts[i].is_writable, MonomonsError::WrongHeroDef);
        let mut hero = hero_at(&ctx.remaining_accounts[i], id)?;
        hero.locked = true;
        hero.exit(&crate::ID)?;
        has[hero.rarity as usize] = true;
        slots[i] = HeroSlot { hero_id: id, rarity: hero.rarity as u8, supply: input_slot.supply, minted: 0, burned: 0 };
    }
    require!(has.iter().all(|h| *h), MonomonsError::BadRoster);
    if let Some(f) = input.featured {
        let ok = slots[..n].iter().any(|s| s.hero_id == f && s.rarity == Rarity::Five as u8);
        require!(ok, MonomonsError::BadRoster);
    }
    slots[..n]
        .iter()
        .try_fold(0u32, |sum, s| sum.checked_add(s.supply))
        .ok_or(ProgramError::ArithmeticOverflow)?;

    ctx.accounts.banner.set_inner(Banner {
        banner_id,
        price: input.price,
        start_ts: input.start_ts,
        end_ts: input.end_ts,
        featured: input.featured,
        slots,
        slot_count: n as u8,
        pending: 0,
        bump: ctx.bumps.banner,
    });
    Ok(())
}

#[derive(Accounts)]
#[instruction(enemy_id: u64, hero_id: u16)]
pub struct CreateEnemy<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump, has_one = admin @ MonomonsError::NotAdmin)]
    pub config: Account<'info, Config>,
    #[account(mut, constraint = hero.hero_id == hero_id @ MonomonsError::WrongHeroDef)]
    pub hero: Account<'info, HeroDef>,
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
    hero_id: u16,
    reward_bps: u16,
    min_wager: u64,
    max_wager: u64,
    max_rarity: Rarity,
) -> Result<()> {
    require!(0 < min_wager && min_wager <= max_wager, MonomonsError::WagerOutOfRange);
    ctx.accounts.hero.locked = true;
    ctx.accounts.enemy.set_inner(Enemy {
        enemy_id,
        hero_id,
        reward_bps,
        min_wager,
        max_wager,
        max_rarity,
        bump: ctx.bumps.enemy,
    });
    Ok(())
}

/// The three HeroDefs are passed as remaining accounts, in order.
#[derive(Accounts)]
pub struct SetLoaners<'info> {
    pub admin: Signer<'info>,
    #[account(mut, seeds = [b"config"], bump = config.bump, has_one = admin @ MonomonsError::NotAdmin)]
    pub config: Account<'info, Config>,
}

/// Picks the loaner trio `register` grants. Three distinct 3★ heroes that exist.
pub fn set_loaners<'info>(ctx: Context<'info, SetLoaners<'info>>, hero_ids: [u16; 3]) -> Result<()> {
    require!(
        ctx.remaining_accounts.len() == 3
            && hero_ids[0] != hero_ids[1]
            && hero_ids[0] != hero_ids[2]
            && hero_ids[1] != hero_ids[2],
        MonomonsError::BadLoaners
    );
    for (info, id) in ctx.remaining_accounts.iter().zip(hero_ids) {
        require!(hero_at(info, id)?.rarity == Rarity::Three, MonomonsError::BadLoaners);
    }
    ctx.accounts.config.loaners = Some(hero_ids);
    Ok(())
}

#[derive(Accounts)]
pub struct SetRandomnessSource<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    /// CHECK: a config written before `randomness_source` existed is one byte shorter and cannot be
    /// parsed until it is grown, so the handler grows it, then parses it and checks the admin.
    #[account(mut, seeds = [b"config"], bump, owner = crate::ID)]
    pub config: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

pub fn set_randomness_source(ctx: Context<SetRandomnessSource>, source: RandomnessSource) -> Result<()> {
    let a = &ctx.accounts;
    let info = a.config.to_account_info();
    let len = 8 + Config::INIT_SPACE;
    if info.data_len() < len {
        let shortfall = Rent::get()?.minimum_balance(len).saturating_sub(info.lamports());
        if shortfall > 0 {
            let accounts = anchor_lang::system_program::Transfer { from: a.admin.to_account_info(), to: info.clone() };
            anchor_lang::system_program::transfer(CpiContext::new(a.system_program.key(), accounts), shortfall)?;
        }
        info.resize(len)?;
    }
    let mut config = Config::try_deserialize(&mut &info.try_borrow_data()?[..])?;
    require_keys_eq!(config.admin, a.admin.key(), MonomonsError::NotAdmin);
    config.randomness_source = source;
    config.try_serialize(&mut &mut info.try_borrow_mut_data()?[..])?;
    Ok(())
}
