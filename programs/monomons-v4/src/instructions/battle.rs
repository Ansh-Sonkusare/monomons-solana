use anchor_lang::prelude::*;
use anchor_spl::token::{self, CloseAccount, Mint, Token, TokenAccount, Transfer};

use super::{bps_of, transfer_from_config};
use crate::combat::{self, Fighter};
use crate::errors::MonomonsError;
use crate::gacha::sub_seed;
use crate::randomness;
use crate::state::{Battle, Character, Config, Enemy, HeroDef, Mode, RandomnessSource, Status, CHALLENGER, OPPONENT};
use crate::constellation::{effective_kit, effective_stats};
use crate::types::{Duel, Kit, Move, Stats};

#[event]
pub struct BattleFinished {
    pub battle: Pubkey,
    pub mode: Mode,
    pub winner: u8,
    pub turns: u16,
    /// MONO paid to the winning player (0 when a PvE enemy wins).
    pub payout: u64,
}

/// A hero's stats and kit at a Character's constellation. Level 0 is the HeroDef as stored.
struct Effective {
    stats: Stats,
    kit: Kit,
}

impl Effective {
    fn new(hero: &HeroDef, level: u8) -> Self {
        Effective {
            stats: effective_stats(&hero.stats, &hero.constellations, level),
            kit: effective_kit(&hero.kit, &hero.constellations, level),
        }
    }
    fn fighter(&self) -> Fighter<'_> {
        Fighter { stats: self.stats, kit: &self.kit }
    }
}

fn not_loaner(character: &Character) -> Result<()> {
    require!(!character.loaner, MonomonsError::LoanerLocked);
    Ok(())
}

fn max_hp(f: [&Fighter; 2]) -> [u16; 2] {
    [f[0].stats.hp, f[1].stats.hp]
}

fn lockable(character: &Character) -> Result<()> {
    require!(!character.listed, MonomonsError::CharacterListed);
    require!(!character.in_battle, MonomonsError::AlreadyInBattle);
    Ok(())
}

fn escrow_wager<'info>(
    token_program: &Program<'info, Token>,
    player: &Signer<'info>,
    from: &Account<'info, TokenAccount>,
    escrow: &Account<'info, TokenAccount>,
    wager: u64,
) -> Result<()> {
    require!(from.amount >= wager, MonomonsError::NotEnoughMono);
    let accounts = Transfer {
        from: from.to_account_info(),
        to: escrow.to_account_info(),
        authority: player.to_account_info(),
    };
    token::transfer(CpiContext::new(token_program.key(), accounts), wager)
}

fn deadline(config: &Config) -> Result<u64> {
    Ok(Clock::get()?
        .slot
        .checked_add(config.turn_timeout_slots)
        .ok_or(ProgramError::ArithmeticOverflow)?)
}

/// The battle's MONO: its escrow, the arena vault, and who gets the rent back.
pub struct Pot<'a, 'info> {
    pub config: &'a Account<'info, Config>,
    pub escrow: &'a Account<'info, TokenAccount>,
    pub vault: &'a Account<'info, TokenAccount>,
    pub token_program: &'a Program<'info, Token>,
    pub rent_to: AccountInfo<'info>,
}

impl<'a, 'info> Pot<'a, 'info> {
    fn pay(&self, from: &Account<'info, TokenAccount>, to: AccountInfo<'info>, amount: u64) -> Result<()> {
        transfer_from_config(self.token_program, self.config, from.to_account_info(), to, amount)
    }

    /// PvP: the winner takes both wagers minus the battle fee, which goes to the arena vault.
    fn settle_pvp(&self, wager: u64, winner_mono: AccountInfo<'info>) -> Result<u64> {
        let pot = wager.checked_mul(2).ok_or(ProgramError::ArithmeticOverflow)?;
        let fee = bps_of(pot, self.config.battle_fee_bps)?;
        let payout = pot.checked_sub(fee).ok_or(ProgramError::ArithmeticOverflow)?;
        self.pay(self.escrow, winner_mono, payout)?;
        self.pay(self.escrow, self.vault.to_account_info(), fee)?;
        Ok(payout)
    }

    /// PvE: a win returns the wager plus a reward capped by the vault; a loss sends the wager to the vault.
    fn settle_pve(&self, wager: u64, player_won: bool, reward_bps: u16, player_mono: AccountInfo<'info>) -> Result<u64> {
        if !player_won {
            self.pay(self.escrow, self.vault.to_account_info(), wager)?;
            return Ok(0);
        }
        let reward = bps_of(wager, reward_bps)?.min(self.vault.amount);
        self.pay(self.escrow, player_mono.clone(), wager)?;
        self.pay(self.vault, player_mono, reward)?;
        Ok(wager.checked_add(reward).ok_or(ProgramError::ArithmeticOverflow)?)
    }

    fn close_escrow(&self) -> Result<()> {
        let accounts = CloseAccount {
            account: self.escrow.to_account_info(),
            destination: self.rent_to.clone(),
            authority: self.config.to_account_info(),
        };
        token::close_account(CpiContext::new_with_signer(
            self.token_program.key(),
            accounts,
            &[&[b"config", &[self.config.bump]]],
        ))
    }
}

/// Ends the battle: unlock its characters, emit the result, close escrow and battle with rent to the challenger.
fn finish<'info>(
    battle: &mut Account<'info, Battle>,
    pot: &Pot<'_, 'info>,
    characters: &mut [&mut Account<'info, Character>],
    winner: u8,
    payout: u64,
) -> Result<()> {
    for c in characters.iter_mut() {
        c.in_battle = false;
    }
    battle.status = Status::Finished;
    battle.winner = winner;
    emit!(BattleFinished {
        battle: battle.key(),
        mode: battle.mode,
        winner,
        turns: battle.duel.turns,
        payout,
    });
    pot.close_escrow()?;
    battle.close(pot.rent_to.clone())
}

fn reset_deadline(battle: &mut Battle, config: &Config) -> Result<()> {
    battle.deadline_slot = deadline(config)?;
    Ok(())
}

// ---------- PvP ----------

/// `init_if_needed` on the battle so a character that is already a challenger reaches the handler
/// and fails with `AlreadyInBattle`.
#[derive(Accounts)]
pub struct CreateChallenge<'info> {
    #[account(mut)]
    pub challenger: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, constraint = character.owner == challenger.key() @ MonomonsError::NotOwner)]
    pub character: Box<Account<'info, Character>>,
    #[account(
        init_if_needed,
        payer = challenger,
        space = 8 + Battle::INIT_SPACE,
        seeds = [b"battle", character.key().as_ref()],
        bump
    )]
    pub battle: Box<Account<'info, Battle>>,
    #[account(
        init_if_needed,
        payer = challenger,
        seeds = [b"battle_escrow", battle.key().as_ref()],
        bump,
        token::mint = mono_mint,
        token::authority = config
    )]
    pub escrow: Box<Account<'info, TokenAccount>>,
    #[account(seeds = [b"mono_mint"], bump)]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(mut, token::mint = mono_mint, token::authority = challenger)]
    pub challenger_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

pub fn create_challenge(mut ctx: Context<CreateChallenge>, wager: u64, target: Option<Pubkey>) -> Result<()> {
    let a = &mut ctx.accounts;
    not_loaner(&a.character)?;
    lockable(&a.character)?;
    require!(wager > 0, MonomonsError::ZeroWager);
    escrow_wager(&a.token_program, &a.challenger, &a.challenger_mono, &a.escrow, wager)?;
    a.character.in_battle = true;
    a.battle.set_inner(Battle {
        mode: Mode::Pvp,
        status: Status::Open,
        challenger: a.challenger.key(),
        challenger_char: a.character.key(),
        opponent: Pubkey::default(),
        opponent_char: Pubkey::default(),
        target,
        enemy: Pubkey::default(),
        wager,
        duel: Duel::default(),
        deadline_slot: 0,
        pending_move: Move::Basic,
        pending_randomness: Pubkey::default(),
        pending_target_slot: None,
        winner: 0,
        bump: ctx.bumps.battle,
    });
    Ok(())
}

#[derive(Accounts)]
pub struct CancelChallenge<'info> {
    #[account(mut)]
    pub challenger: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(
        mut,
        close = challenger,
        seeds = [b"battle", battle.challenger_char.as_ref()],
        bump = battle.bump,
        constraint = battle.challenger == challenger.key() @ MonomonsError::NotChallenger
    )]
    pub battle: Box<Account<'info, Battle>>,
    #[account(mut, seeds = [b"battle_escrow", battle.key().as_ref()], bump)]
    pub escrow: Box<Account<'info, TokenAccount>>,
    #[account(seeds = [b"arena_vault"], bump)]
    pub arena_vault: Box<Account<'info, TokenAccount>>,
    #[account(mut, address = battle.challenger_char)]
    pub character: Box<Account<'info, Character>>,
    #[account(mut, token::authority = challenger)]
    pub challenger_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
}

pub fn cancel_challenge(mut ctx: Context<CancelChallenge>) -> Result<()> {
    let a = &mut ctx.accounts;
    require!(a.battle.status == Status::Open, MonomonsError::NotOpen);
    let pot = Pot {
        config: &a.config,
        escrow: &a.escrow,
        vault: &a.arena_vault,
        token_program: &a.token_program,
        rent_to: a.challenger.to_account_info(),
    };
    pot.pay(&a.escrow, a.challenger_mono.to_account_info(), a.battle.wager)?;
    pot.close_escrow()?;
    a.character.in_battle = false;
    Ok(())
}

#[derive(Accounts)]
pub struct AcceptChallenge<'info> {
    pub accepter: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [b"battle", battle.challenger_char.as_ref()], bump = battle.bump)]
    pub battle: Box<Account<'info, Battle>>,
    #[account(mut, seeds = [b"battle_escrow", battle.key().as_ref()], bump)]
    pub escrow: Box<Account<'info, TokenAccount>>,
    #[account(address = battle.challenger_char)]
    pub challenger_char: Box<Account<'info, Character>>,
    #[account(constraint = challenger_hero.hero_id == challenger_char.hero_id @ MonomonsError::WrongHeroDef)]
    pub challenger_hero: Box<Account<'info, HeroDef>>,
    #[account(mut, constraint = character.owner == accepter.key() @ MonomonsError::NotOwner)]
    pub character: Box<Account<'info, Character>>,
    #[account(constraint = hero.hero_id == character.hero_id @ MonomonsError::WrongHeroDef)]
    pub hero: Box<Account<'info, HeroDef>>,
    #[account(mut, token::mint = escrow.mint, token::authority = accepter)]
    pub accepter_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
}

pub fn accept_challenge(mut ctx: Context<AcceptChallenge>) -> Result<()> {
    let a = &mut ctx.accounts;
    let battle = &mut a.battle;
    require!(battle.status == Status::Open, MonomonsError::NotOpen);
    if let Some(target) = battle.target {
        require_keys_eq!(target, a.accepter.key(), MonomonsError::NotTarget);
    }
    require_keys_neq!(battle.challenger, a.accepter.key(), MonomonsError::OwnChallenge);
    not_loaner(&a.character)?;
    lockable(&a.character)?;
    escrow_wager(&a.token_program, &a.accepter, &a.accepter_mono, &a.escrow, battle.wager)?;

    a.character.in_battle = true;
    battle.opponent = a.accepter.key();
    battle.opponent_char = a.character.key();
    let f = [
        Effective::new(&a.challenger_hero, a.challenger_char.constellation),
        Effective::new(&a.hero, a.character.constellation),
    ];
    battle.duel = combat::new_duel(&f[0].fighter(), &f[1].fighter());
    battle.deadline_slot = deadline(&a.config)?;
    battle.status = Status::Active;
    Ok(())
}

#[derive(Accounts)]
pub struct TakeTurn<'info> {
    pub player: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [b"battle", battle.challenger_char.as_ref()], bump = battle.bump)]
    pub battle: Box<Account<'info, Battle>>,
    #[account(mut, seeds = [b"battle_escrow", battle.key().as_ref()], bump)]
    pub escrow: Box<Account<'info, TokenAccount>>,
    #[account(mut, seeds = [b"arena_vault"], bump)]
    pub arena_vault: Box<Account<'info, TokenAccount>>,
    #[account(mut, address = battle.challenger_char @ MonomonsError::WrongBattleAccount)]
    pub challenger_char: Box<Account<'info, Character>>,
    /// `Option` so a battle with no opponent yet reaches the handler and fails with `NotActive`.
    #[account(mut, address = battle.opponent_char @ MonomonsError::WrongBattleAccount)]
    pub opponent_char: Option<Box<Account<'info, Character>>>,
    #[account(constraint = challenger_hero.hero_id == challenger_char.hero_id @ MonomonsError::WrongHeroDef)]
    pub challenger_hero: Box<Account<'info, HeroDef>>,
    #[account(constraint = opponent_char.as_ref().is_some_and(|c| c.hero_id == opponent_hero.hero_id) @ MonomonsError::WrongHeroDef)]
    pub opponent_hero: Option<Box<Account<'info, HeroDef>>>,
    #[account(mut, token::authority = battle.challenger)]
    pub challenger_mono: Box<Account<'info, TokenAccount>>,
    #[account(mut, token::authority = battle.opponent)]
    pub opponent_mono: Option<Box<Account<'info, TokenAccount>>>,
    /// CHECK: receives the battle's rent.
    #[account(mut, address = battle.challenger @ MonomonsError::WrongBattleAccount)]
    pub challenger: UncheckedAccount<'info>,
    pub token_program: Program<'info, Token>,
}

pub fn take_turn(mut ctx: Context<TakeTurn>, mv: Move) -> Result<()> {
    let a = &mut ctx.accounts;
    let battle = &mut a.battle;
    require!(
        battle.mode == Mode::Pvp && battle.status == Status::Active,
        MonomonsError::NotActive
    );
    let side = battle.duel.to_move;
    let mover = if side == CHALLENGER { battle.challenger } else { battle.opponent };
    require_keys_eq!(mover, a.player.key(), MonomonsError::NotYourTurn);
    require!(Clock::get()?.slot <= battle.deadline_slot, MonomonsError::TurnExpired);
    let (Some(opponent_char), Some(opponent_mono), Some(opponent_hero)) =
        (a.opponent_char.as_mut(), a.opponent_mono.as_ref(), a.opponent_hero.as_ref())
    else {
        return err!(MonomonsError::WrongBattleAccount);
    };

    let e = [
        Effective::new(&a.challenger_hero, a.challenger_char.constellation),
        Effective::new(opponent_hero, opponent_char.constellation),
    ];
    let f = [e[0].fighter(), e[1].fighter()];
    combat::act(&mut battle.duel, [&f[0], &f[1]], side, mv)?;

    let Some(winner) = combat::winner(&battle.duel, max_hp([&f[0], &f[1]])) else {
        return reset_deadline(battle, &a.config);
    };
    reset_deadline(battle, &a.config)?;
    let pot = Pot {
        config: &a.config,
        escrow: &a.escrow,
        vault: &a.arena_vault,
        token_program: &a.token_program,
        rent_to: a.challenger.to_account_info(),
    };
    let winner_mono = if winner == CHALLENGER { &a.challenger_mono } else { opponent_mono };
    let payout = pot.settle_pvp(battle.wager, winner_mono.to_account_info())?;
    finish(battle, &pot, &mut [&mut a.challenger_char, opponent_char], winner, payout)
}

// ---------- PvE ----------

#[derive(Accounts)]
pub struct StartPve<'info> {
    #[account(mut)]
    pub player: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, constraint = character.owner == player.key() @ MonomonsError::NotOwner)]
    pub character: Box<Account<'info, Character>>,
    #[account(constraint = hero.hero_id == character.hero_id @ MonomonsError::WrongHeroDef)]
    pub hero: Box<Account<'info, HeroDef>>,
    #[account(seeds = [b"enemy", enemy.enemy_id.to_le_bytes().as_ref()], bump = enemy.bump)]
    pub enemy: Box<Account<'info, Enemy>>,
    #[account(constraint = enemy_hero.hero_id == enemy.hero_id @ MonomonsError::WrongHeroDef)]
    pub enemy_hero: Box<Account<'info, HeroDef>>,
    #[account(
        init_if_needed,
        payer = player,
        space = 8 + Battle::INIT_SPACE,
        seeds = [b"battle", character.key().as_ref()],
        bump
    )]
    pub battle: Box<Account<'info, Battle>>,
    #[account(
        init_if_needed,
        payer = player,
        seeds = [b"battle_escrow", battle.key().as_ref()],
        bump,
        token::mint = mono_mint,
        token::authority = config
    )]
    pub escrow: Box<Account<'info, TokenAccount>>,
    #[account(seeds = [b"mono_mint"], bump)]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(mut, token::mint = mono_mint, token::authority = player)]
    pub player_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

pub fn start_pve(mut ctx: Context<StartPve>, wager: u64) -> Result<()> {
    let a = &mut ctx.accounts;
    lockable(&a.character)?;
    require!(a.hero.rarity <= a.enemy.max_rarity, MonomonsError::RarityTooHigh);
    require!(
        a.enemy.min_wager <= wager && wager <= a.enemy.max_wager,
        MonomonsError::WagerOutOfRange
    );
    escrow_wager(&a.token_program, &a.player, &a.player_mono, &a.escrow, wager)?;
    a.character.in_battle = true;
    let duel = combat::new_duel(
        &Effective::new(&a.hero, a.character.constellation).fighter(),
        &Effective::new(&a.enemy_hero, 0).fighter(),
    );
    a.battle.set_inner(Battle {
        mode: Mode::Pve,
        status: Status::Active,
        challenger: a.player.key(),
        challenger_char: a.character.key(),
        opponent: Pubkey::default(),
        opponent_char: Pubkey::default(),
        target: None,
        enemy: a.enemy.key(),
        wager,
        duel,
        deadline_slot: deadline(&a.config)?,
        pending_move: Move::Basic,
        pending_randomness: Pubkey::default(),
        pending_target_slot: None,
        winner: 0,
        bump: ctx.bumps.battle,
    });
    Ok(())
}

#[derive(Accounts)]
pub struct CommitPveTurn<'info> {
    pub player: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [b"battle", battle.challenger_char.as_ref()], bump = battle.bump)]
    pub battle: Box<Account<'info, Battle>>,
    #[account(address = battle.challenger_char @ MonomonsError::WrongBattleAccount)]
    pub character: Box<Account<'info, Character>>,
    #[account(constraint = hero.hero_id == character.hero_id @ MonomonsError::WrongHeroDef)]
    pub hero: Box<Account<'info, HeroDef>>,
    /// CHECK: Switchboard: parsed by `randomness::commit`. SlotHashes: must be the SlotHashes sysvar.
    pub randomness_account: UncheckedAccount<'info>,
}

pub fn commit_pve_turn(mut ctx: Context<CommitPveTurn>, mv: Move) -> Result<()> {
    let a = &mut ctx.accounts;
    let battle = &mut a.battle;
    require!(
        battle.mode == Mode::Pve
            && battle.status == Status::Active
            && battle.challenger == a.player.key(),
        MonomonsError::NotYourTurn
    );
    let slot = Clock::get()?.slot;
    require!(slot <= battle.deadline_slot, MonomonsError::TurnExpired);
    let source = a.config.randomness_source;
    if source == RandomnessSource::SlotHashes {
        require_keys_eq!(a.randomness_account.key(), randomness::SLOT_HASHES, MonomonsError::WrongRandomness);
    }
    battle.pending_target_slot = randomness::commit(source, &a.randomness_account)?;
    combat::can(&battle.duel, &Effective::new(&a.hero, a.character.constellation).fighter(), CHALLENGER as usize, mv)?;

    battle.pending_move = mv;
    battle.pending_randomness = a.randomness_account.key();
    battle.status = Status::AwaitingRandomness;
    battle.deadline_slot = deadline(&a.config)?;
    Ok(())
}

#[derive(Accounts)]
pub struct ResolvePveTurn<'info> {
    pub resolver: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [b"battle", battle.challenger_char.as_ref()], bump = battle.bump)]
    pub battle: Box<Account<'info, Battle>>,
    /// CHECK: Switchboard: parsed by `randomness::value`. SlotHashes: the sysvar, checked by address.
    #[account(address = battle.pending_randomness @ MonomonsError::WrongRandomness)]
    pub randomness_account: UncheckedAccount<'info>,
    #[account(mut, seeds = [b"battle_escrow", battle.key().as_ref()], bump)]
    pub escrow: Box<Account<'info, TokenAccount>>,
    #[account(mut, seeds = [b"arena_vault"], bump)]
    pub arena_vault: Box<Account<'info, TokenAccount>>,
    #[account(mut, address = battle.challenger_char @ MonomonsError::WrongBattleAccount)]
    pub character: Box<Account<'info, Character>>,
    #[account(constraint = hero.hero_id == character.hero_id @ MonomonsError::WrongHeroDef)]
    pub hero: Box<Account<'info, HeroDef>>,
    #[account(address = battle.enemy @ MonomonsError::WrongBattleAccount)]
    pub enemy: Box<Account<'info, Enemy>>,
    #[account(constraint = enemy_hero.hero_id == enemy.hero_id @ MonomonsError::WrongHeroDef)]
    pub enemy_hero: Box<Account<'info, HeroDef>>,
    #[account(mut, token::authority = battle.challenger)]
    pub player_mono: Box<Account<'info, TokenAccount>>,
    /// CHECK: receives the battle's rent.
    #[account(mut, address = battle.challenger @ MonomonsError::WrongBattleAccount)]
    pub challenger: UncheckedAccount<'info>,
    pub token_program: Program<'info, Token>,
}

pub fn resolve_pve_turn(mut ctx: Context<ResolvePveTurn>) -> Result<()> {
    let a = &mut ctx.accounts;
    let battle = &mut a.battle;
    require!(
        battle.status == Status::AwaitingRandomness,
        MonomonsError::NotAwaitingRandomness
    );
    let key = battle.key();
    let ra = a.randomness_account.to_account_info();
    let value = randomness::value(&ra, Some(&ra), battle.pending_target_slot, &key)?;

    let e = [Effective::new(&a.hero, a.character.constellation), Effective::new(&a.enemy_hero, 0)];
    let f = [e[0].fighter(), e[1].fighter()];
    let fs = [&f[0], &f[1]];
    let hp = max_hp(fs);
    let wanted = battle.pending_move;
    let mut k = 0u8;
    let duel = &mut battle.duel;
    enemy_acts(duel, fs, hp, &value, &mut k)?;
    if combat::winner(duel, hp).is_none() && duel.to_move == CHALLENGER {
        let mv = if combat::can(duel, fs[0], CHALLENGER as usize, wanted).is_ok() { wanted } else { Move::Basic };
        combat::act(duel, fs, CHALLENGER, mv)?;
        enemy_acts(duel, fs, hp, &value, &mut k)?;
    }
    battle.pending_randomness = Pubkey::default();
    battle.pending_target_slot = None;
    reset_deadline(battle, &a.config)?;

    let Some(winner) = combat::winner(&battle.duel, hp) else {
        battle.status = Status::Active;
        return Ok(());
    };
    let pot = Pot {
        config: &a.config,
        escrow: &a.escrow,
        vault: &a.arena_vault,
        token_program: &a.token_program,
        rent_to: a.challenger.to_account_info(),
    };
    let payout = pot.settle_pve(
        battle.wager,
        winner == CHALLENGER,
        a.enemy.reward_bps,
        a.player_mono.to_account_info(),
    )?;
    finish(battle, &pot, &mut [&mut a.character], winner, payout)
}

/// The enemy acts while it holds the turn: it may be faster, or the player may be stunned. At most 4 acts
/// per resolve, counted across both calls with `k`, which also picks each act's sub-seed.
fn enemy_acts(duel: &mut Duel, f: [&Fighter; 2], hp: [u16; 2], value: &[u8; 32], k: &mut u8) -> Result<()> {
    while duel.to_move == OPPONENT && combat::winner(duel, hp).is_none() && *k < 4 {
        let mv = combat::enemy_move(duel, f[1], OPPONENT, &sub_seed(value, *k));
        combat::act(duel, f, OPPONENT, mv)?;
        *k += 1;
    }
    Ok(())
}

// ---------- Timeouts ----------

#[derive(Accounts)]
pub struct ClaimTimeout<'info> {
    pub claimer: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [b"battle", battle.challenger_char.as_ref()], bump = battle.bump)]
    pub battle: Box<Account<'info, Battle>>,
    #[account(mut, seeds = [b"battle_escrow", battle.key().as_ref()], bump)]
    pub escrow: Box<Account<'info, TokenAccount>>,
    #[account(mut, seeds = [b"arena_vault"], bump)]
    pub arena_vault: Box<Account<'info, TokenAccount>>,
    #[account(mut, address = battle.challenger_char @ MonomonsError::WrongBattleAccount)]
    pub challenger_char: Box<Account<'info, Character>>,
    #[account(mut, token::authority = battle.challenger)]
    pub challenger_mono: Box<Account<'info, TokenAccount>>,
    /// PvP only.
    #[account(mut, address = battle.opponent_char @ MonomonsError::WrongBattleAccount)]
    pub opponent_char: Option<Box<Account<'info, Character>>>,
    /// PvP only.
    #[account(mut, token::authority = battle.opponent)]
    pub opponent_mono: Option<Box<Account<'info, TokenAccount>>>,
    /// CHECK: receives the battle's rent.
    #[account(mut, address = battle.challenger @ MonomonsError::WrongBattleAccount)]
    pub challenger: UncheckedAccount<'info>,
    pub token_program: Program<'info, Token>,
}

/// After the deadline the side that had to act loses: in PvE that is always the player,
/// who either has not committed a move or committed randomness that was never revealed.
pub fn claim_timeout(mut ctx: Context<ClaimTimeout>) -> Result<()> {
    let a = &mut ctx.accounts;
    let battle = &mut a.battle;
    require!(
        matches!(battle.status, Status::Active | Status::AwaitingRandomness),
        MonomonsError::NotActive
    );
    require!(Clock::get()?.slot > battle.deadline_slot, MonomonsError::NotExpired);

    let pot = Pot {
        config: &a.config,
        escrow: &a.escrow,
        vault: &a.arena_vault,
        token_program: &a.token_program,
        rent_to: a.challenger.to_account_info(),
    };
    match battle.mode {
        Mode::Pve => {
            pot.settle_pve(battle.wager, false, 0, a.challenger_mono.to_account_info())?;
            finish(battle, &pot, &mut [&mut a.challenger_char], OPPONENT, 0)
        }
        Mode::Pvp => {
            let (Some(opponent_char), Some(opponent_mono)) = (a.opponent_char.as_mut(), a.opponent_mono.as_ref()) else {
                return err!(MonomonsError::WrongBattleAccount);
            };
            let winner = 1 - battle.duel.to_move;
            let winner_mono = if winner == CHALLENGER { &a.challenger_mono } else { opponent_mono };
            let payout = pot.settle_pvp(battle.wager, winner_mono.to_account_info())?;
            finish(battle, &pot, &mut [&mut a.challenger_char, opponent_char], winner, payout)
        }
    }
}
