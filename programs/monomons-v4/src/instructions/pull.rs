use anchor_lang::prelude::*;
use anchor_spl::token::{self, Burn, Mint, Token, TokenAccount};

use crate::constants::ABANDON_SLOTS;
use crate::errors::MonomonsError;
use crate::gacha;
use crate::randomness;
use crate::randomness::{SlotHash, TARGET_DELAY};
use crate::state::{Banner, Character, Config, Pity, Pull};
use crate::types::MULTI;

#[event]
pub struct PullRevealed {
    pub pull: Pubkey,
    pub heroes: Vec<u16>,
    pub serials: Vec<u32>,
    pub since_five: u8,
    pub since_four: u8,
    pub guaranteed: bool,
}

#[derive(Accounts)]
pub struct PullCtx<'info> {
    #[account(mut)]
    pub player: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [b"banner", banner.banner_id.to_le_bytes().as_ref()], bump = banner.bump)]
    pub banner: Box<Account<'info, Banner>>,
    #[account(
        init_if_needed,
        payer = player,
        space = 8 + Pity::INIT_SPACE,
        seeds = [b"pity", banner.key().as_ref(), player.key().as_ref()],
        bump
    )]
    pub pity: Box<Account<'info, Pity>>,
    /// One randomness request gives exactly one pull: the pull PDA is seeded by it. With SlotHashes
    /// the client passes any unused key instead.
    #[account(
        init,
        payer = player,
        space = 8 + Pull::INIT_SPACE,
        seeds = [b"pull", randomness_account.key().as_ref()],
        bump
    )]
    pub pull: Box<Account<'info, Pull>>,
    /// CHECK: Switchboard: parsed by `randomness::commit`. SlotHashes: only a seed.
    pub randomness_account: UncheckedAccount<'info>,
    #[account(mut, seeds = [b"mono_mint"], bump)]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(mut, token::mint = mono_mint, token::authority = player)]
    pub player_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

/// `count` is 1 or 10. A 10-pull is one pull: one randomness account, one reveal.
pub fn pull(mut ctx: Context<PullCtx>, count: u8) -> Result<()> {
    let a = &mut ctx.accounts;
    require!(count == 1 || count == MULTI, MonomonsError::BadPullCount);
    let clock = Clock::get()?;
    let target_slot = randomness::commit(a.config.randomness_source, &a.randomness_account)?;

    let banner = &mut a.banner;
    require!(
        banner.start_ts <= clock.unix_timestamp && clock.unix_timestamp < banner.end_ts,
        MonomonsError::BannerNotOpen
    );
    a.pity.bump = ctx.bumps.pity;
    require!(a.pity.in_flight.is_none(), MonomonsError::PullInFlight);

    let reserved = banner
        .minted()
        .checked_add(banner.pending)
        .and_then(|r| r.checked_add(count as u32))
        .ok_or(ProgramError::ArithmeticOverflow)?;
    require!(reserved <= banner.total_supply(), MonomonsError::SoldOut);
    let cost = banner.price.checked_mul(count as u64).ok_or(ProgramError::ArithmeticOverflow)?;
    require!(a.player_mono.amount >= cost, MonomonsError::NotEnoughMono);

    let accounts = Burn {
        mint: a.mono_mint.to_account_info(),
        from: a.player_mono.to_account_info(),
        authority: a.player.to_account_info(),
    };
    token::burn(CpiContext::new(a.token_program.key(), accounts), cost)?;

    banner.pending = banner.pending.checked_add(count as u32).ok_or(ProgramError::ArithmeticOverflow)?;
    a.pity.in_flight = Some(a.pull.key());
    a.pull.set_inner(Pull {
        player: a.player.key(),
        banner: banner.key(),
        randomness: a.randomness_account.key(),
        count,
        pulled_slot: clock.slot,
        revealed: false,
        bump: ctx.bumps.pull,
        target_slot,
    });
    Ok(())
}

/// Anyone may reveal; the characters always go to `pull.player`. The `count` character PDAs
/// `["character", pull, i]` are passed as remaining accounts.
#[derive(Accounts)]
pub struct Reveal<'info> {
    #[account(mut)]
    pub revealer: Signer<'info>,
    /// CHECK: only compared with `pull.player`.
    #[account(address = pull.player @ MonomonsError::WrongPuller)]
    pub puller: UncheckedAccount<'info>,
    #[account(mut, address = pull.banner)]
    pub banner: Box<Account<'info, Banner>>,
    #[account(mut, seeds = [b"pity", banner.key().as_ref(), puller.key().as_ref()], bump = pity.bump)]
    pub pity: Box<Account<'info, Pity>>,
    /// Seeded by the randomness account, so the randomness passed here is the one stored at pull time.
    #[account(mut, seeds = [b"pull", randomness_account.key().as_ref()], bump = pull.bump)]
    pub pull: Box<Account<'info, Pull>>,
    /// CHECK: Switchboard: parsed by `randomness::value`. SlotHashes: only the pull's seed.
    pub randomness_account: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
    /// CHECK: SlotHashes pulls only; `randomness::slot_hash` checks the address.
    pub slot_hashes: Option<UncheckedAccount<'info>>,
}

/// Creates the character PDA at `info` (which may already hold lamports) and writes `data` into it.
pub(super) fn init_character<'info>(
    info: &AccountInfo<'info>,
    revealer: &AccountInfo<'info>,
    system_program: &AccountInfo<'info>,
    seeds: &[&[u8]],
    data: &Character,
) -> Result<()> {
    use anchor_lang::system_program as sys;
    let space = 8 + Character::INIT_SPACE;
    let rent = Rent::get()?.minimum_balance(space);
    let signer: &[&[&[u8]]] = &[seeds];
    let shortfall = rent.saturating_sub(info.lamports());
    if shortfall > 0 {
        sys::transfer(
            CpiContext::new(system_program.key(), sys::Transfer { from: revealer.clone(), to: info.clone() }),
            shortfall,
        )?;
    }
    sys::allocate(
        CpiContext::new_with_signer(system_program.key(), sys::Allocate { account_to_allocate: info.clone() }, signer),
        space as u64,
    )?;
    sys::assign(
        CpiContext::new_with_signer(system_program.key(), sys::Assign { account_to_assign: info.clone() }, signer),
        &crate::ID,
    )?;
    let mut buf = info.try_borrow_mut_data()?;
    data.try_serialize(&mut &mut buf[..])
}

pub fn reveal<'info>(mut ctx: Context<'info, Reveal<'info>>) -> Result<()> {
    let a = &mut ctx.accounts;
    require!(!a.pull.revealed, MonomonsError::AlreadyRevealed);
    let pull_key = a.pull.key();
    let sysvar = a.slot_hashes.as_ref().map(|s| s.to_account_info());
    let value = randomness::value(&a.randomness_account, sysvar.as_ref(), a.pull.target_slot, &pull_key)?;
    let count = a.pull.count;
    require!(ctx.remaining_accounts.len() == count as usize, MonomonsError::WrongCharacterAccount);

    let banner = &mut a.banner;
    let (featured, banner_key) = (banner.featured, banner.key());
    let awards = gacha::draw_many(banner.slots_mut(), featured, &mut a.pity.track, &value, count);
    require!(awards.len() == count as usize, MonomonsError::SoldOut);

    let mut heroes = Vec::with_capacity(awards.len());
    let mut serials = Vec::with_capacity(awards.len());
    for (i, award) in awards.iter().enumerate() {
        let index = [i as u8];
        let (pda, bump) = Pubkey::find_program_address(&[b"character", pull_key.as_ref(), &index], &crate::ID);
        let info = &ctx.remaining_accounts[i];
        require!(info.key == &pda, MonomonsError::WrongCharacterAccount);
        let hero_id = banner.slots()[award.slot].hero_id;
        let character = Character {
            owner: a.pull.player,
            banner: banner_key,
            hero_id,
            serial: award.serial,
            listed: false,
            in_battle: false,
            constellation: 0,
            loaner: false,
            bump,
        };
        init_character(
            info,
            &a.revealer.to_account_info(),
            &a.system_program.to_account_info(),
            &[b"character", pull_key.as_ref(), &index, &[bump]],
            &character,
        )?;
        heroes.push(hero_id);
        serials.push(award.serial);
    }

    banner.pending = banner.pending.checked_sub(count as u32).ok_or(ProgramError::ArithmeticOverflow)?;
    a.pity.in_flight = None;
    a.pull.revealed = true;
    let t = a.pity.track;
    emit!(PullRevealed {
        pull: pull_key,
        heroes,
        serials,
        since_five: t.since_five,
        since_four: t.since_four,
        guaranteed: t.guaranteed,
    });
    Ok(())
}

/// A pull the oracle never revealed would freeze the player's pity and the banner's reserved supply.
/// After `ABANDON_SLOTS` anyone can release it. There is no refund: a refund would mint MONO.
#[derive(Accounts)]
pub struct AbandonPull<'info> {
    pub caller: Signer<'info>,
    #[account(mut, address = pull.banner)]
    pub banner: Box<Account<'info, Banner>>,
    #[account(mut, seeds = [b"pity", banner.key().as_ref(), pull.player.as_ref()], bump = pity.bump)]
    pub pity: Box<Account<'info, Pity>>,
    #[account(mut, seeds = [b"pull", randomness_account.key().as_ref()], bump = pull.bump)]
    pub pull: Box<Account<'info, Pull>>,
    /// CHECK: only its key, which seeds the pull.
    pub randomness_account: UncheckedAccount<'info>,
}

pub fn abandon_pull(ctx: Context<AbandonPull>) -> Result<()> {
    let a = ctx.accounts;
    require!(!a.pull.revealed, MonomonsError::AlreadyRevealed);
    let due = a.pull.pulled_slot.checked_add(ABANDON_SLOTS).ok_or(ProgramError::ArithmeticOverflow)?;
    require!(Clock::get()?.slot >= due, MonomonsError::NotAbandonable);
    a.banner.pending = a
        .banner
        .pending
        .checked_sub(a.pull.count as u32)
        .ok_or(ProgramError::ArithmeticOverflow)?;
    a.pity.in_flight = None;
    a.pull.revealed = true;
    Ok(())
}

/// Anyone may call. A SlotHashes pull whose target hash has aged out of the sysvar (512 slots) can
/// never be revealed, so it is forfeited. A skipped target is not forfeited: see `RerollPull`.
/// The pull closes to the player, the banner's reserved supply and the player's pity `in_flight` are
/// released and no character is minted. The MONO stays burned (invariant 4), no slot's `minted`
/// moves (invariant 1) and `minted + pending` only falls (invariant 2).
#[derive(Accounts)]
pub struct ForfeitPull<'info> {
    #[account(mut, seeds = [b"pull", pull.randomness.as_ref()], bump = pull.bump, close = player)]
    pub pull: Box<Account<'info, Pull>>,
    /// CHECK: only receives the pull account's rent.
    #[account(mut, address = pull.player @ MonomonsError::WrongPuller)]
    pub player: UncheckedAccount<'info>,
    #[account(mut, address = pull.banner)]
    pub banner: Box<Account<'info, Banner>>,
    #[account(mut, seeds = [b"pity", banner.key().as_ref(), pull.player.as_ref()], bump = pity.bump)]
    pub pity: Box<Account<'info, Pity>>,
    /// CHECK: `randomness::slot_hash` checks the address.
    pub slot_hashes: UncheckedAccount<'info>,
}

pub fn forfeit_pull(ctx: Context<ForfeitPull>) -> Result<()> {
    let a = ctx.accounts;
    require!(!a.pull.revealed, MonomonsError::AlreadyRevealed);
    let target = a.pull.target_slot.ok_or(MonomonsError::WrongRandomness)?;
    require!(
        Clock::get()?.slot > target && matches!(randomness::slot_hash(&a.slot_hashes, target)?, SlotHash::Missing),
        MonomonsError::NotExpired
    );
    a.banner.pending = a
        .banner
        .pending
        .checked_sub(a.pull.count as u32)
        .ok_or(ProgramError::ArithmeticOverflow)?;
    a.pity.in_flight = None;
    Ok(())
}

/// Anyone may call. If the pull's target slot was skipped (the sysvar covers slots on both sides of
/// it but not the slot itself) the player did nothing wrong, so the pull keeps its MONO, `pending`
/// and pity reservation and only gets a new target slot. A target that merely aged out is refused:
/// that one is forfeited. Separate from `reveal` so a failed reveal never half-succeeds.
#[derive(Accounts)]
pub struct RerollPull<'info> {
    #[account(mut, seeds = [b"pull", pull.randomness.as_ref()], bump = pull.bump)]
    pub pull: Box<Account<'info, Pull>>,
    /// CHECK: `randomness::slot_hash` checks the address.
    pub slot_hashes: UncheckedAccount<'info>,
}

pub fn reroll_pull(ctx: Context<RerollPull>) -> Result<()> {
    let a = ctx.accounts;
    require!(!a.pull.revealed, MonomonsError::AlreadyRevealed);
    let target = a.pull.target_slot.ok_or(MonomonsError::WrongRandomness)?;
    let slot = Clock::get()?.slot;
    require!(
        slot > target && matches!(randomness::slot_hash(&a.slot_hashes, target)?, SlotHash::Skipped),
        MonomonsError::NotSkipped
    );
    a.pull.target_slot = Some(slot.checked_add(TARGET_DELAY).ok_or(ProgramError::ArithmeticOverflow)?);
    Ok(())
}
