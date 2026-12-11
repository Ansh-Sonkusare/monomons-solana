use anchor_lang::prelude::*;

pub mod combat;
pub mod constants;
pub mod errors;
pub mod gacha;
pub mod instructions;
pub mod randomness;
pub mod state;

use instructions::*;
pub use state::*;

declare_id!("CSYXJneXt8EAQbhrj5bv14WjHKb3bHF7BLQTgY6NhtSG");

#[program]
pub mod monomons {
    use super::*;

    pub fn initialize(
        ctx: Context<Initialize>,
        mono_price: u64,
        starter_grant: u64,
        resale_fee_bps: u16,
        battle_fee_bps: u16,
        turn_timeout_slots: u64,
    ) -> Result<()> {
        instructions::setup::initialize(ctx, mono_price, starter_grant, resale_fee_bps, battle_fee_bps, turn_timeout_slots)
    }

    pub fn create_banner(ctx: Context<CreateBanner>, banner_id: u64, price: u64, tiers: [(u16, u32); 4]) -> Result<()> {
        instructions::setup::create_banner(ctx, banner_id, price, tiers)
    }

    pub fn register(ctx: Context<Register>) -> Result<()> {
        instructions::wallet::register(ctx)
    }

    pub fn buy_mono(ctx: Context<BuyMono>, amount: u64) -> Result<()> {
        instructions::wallet::buy_mono(ctx, amount)
    }

    pub fn pull(ctx: Context<PullCtx>) -> Result<()> {
        instructions::pull::pull(ctx)
    }

    pub fn reveal(ctx: Context<Reveal>) -> Result<()> {
        instructions::pull::reveal(ctx)
    }

    pub fn list(ctx: Context<List>, price: u64) -> Result<()> {
        instructions::market::list(ctx, price)
    }

    pub fn cancel(ctx: Context<Cancel>) -> Result<()> {
        instructions::market::cancel(ctx)
    }

    pub fn buy(ctx: Context<Buy>, expected_price: u64) -> Result<()> {
        instructions::market::buy(ctx, expected_price)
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
        instructions::setup::create_enemy(ctx, enemy_id, stats, reward_bps, min_wager, max_wager, max_tier)
    }

    pub fn create_challenge(ctx: Context<CreateChallenge>, wager: u64, target: Option<Pubkey>) -> Result<()> {
        instructions::battle::create_challenge(ctx, wager, target)
    }

    pub fn cancel_challenge(ctx: Context<CancelChallenge>) -> Result<()> {
        instructions::battle::cancel_challenge(ctx)
    }

    pub fn accept_challenge(ctx: Context<AcceptChallenge>) -> Result<()> {
        instructions::battle::accept_challenge(ctx)
    }

    pub fn take_turn(ctx: Context<TakeTurn>, mv: u8) -> Result<()> {
        instructions::battle::take_turn(ctx, mv)
    }

    pub fn start_pve(ctx: Context<StartPve>, wager: u64) -> Result<()> {
        instructions::battle::start_pve(ctx, wager)
    }

    pub fn commit_pve_turn(ctx: Context<CommitPveTurn>, mv: u8) -> Result<()> {
        instructions::battle::commit_pve_turn(ctx, mv)
    }

    pub fn resolve_pve_turn(ctx: Context<ResolvePveTurn>) -> Result<()> {
        instructions::battle::resolve_pve_turn(ctx)
    }

    pub fn claim_timeout(ctx: Context<ClaimTimeout>) -> Result<()> {
        instructions::battle::claim_timeout(ctx)
    }
}
