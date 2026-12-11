use anchor_lang::prelude::*;

pub mod combat;
pub mod constellation;
pub mod constants;
pub mod errors;
pub mod gacha;
pub mod instructions;
pub mod randomness;
pub mod state;
pub mod types;
pub mod validate;

use instructions::*;
pub use state::*;
pub use types::*;

declare_id!("JAQCdpdYMFwXgSZGAmd52986gNteKSPVzJGg5JuxMcsu");

#[program]
pub mod monomons_v4 {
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

    pub fn create_hero(ctx: Context<CreateHero>, hero_id: u16, def: HeroInput) -> Result<()> {
        instructions::setup::create_hero(ctx, hero_id, def)
    }

    pub fn create_banner<'info>(
        ctx: Context<'info, CreateBanner<'info>>,
        banner_id: u64,
        input: BannerInput,
    ) -> Result<()> {
        instructions::setup::create_banner(ctx, banner_id, input)
    }

    pub fn set_loaners<'info>(ctx: Context<'info, SetLoaners<'info>>, hero_ids: [u16; 3]) -> Result<()> {
        instructions::setup::set_loaners(ctx, hero_ids)
    }

    pub fn ascend(ctx: Context<Ascend>) -> Result<()> {
        instructions::ascend::ascend(ctx)
    }

    pub fn register<'info>(ctx: Context<'info, Register<'info>>) -> Result<()> {
        instructions::wallet::register(ctx)
    }

    pub fn buy_mono(ctx: Context<BuyMono>, amount: u64) -> Result<()> {
        instructions::wallet::buy_mono(ctx, amount)
    }

    pub fn pull(ctx: Context<PullCtx>, count: u8) -> Result<()> {
        instructions::pull::pull(ctx, count)
    }

    pub fn reveal<'info>(ctx: Context<'info, Reveal<'info>>) -> Result<()> {
        instructions::pull::reveal(ctx)
    }

    pub fn abandon_pull(ctx: Context<AbandonPull>) -> Result<()> {
        instructions::pull::abandon_pull(ctx)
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
        hero_id: u16,
        reward_bps: u16,
        min_wager: u64,
        max_wager: u64,
        max_rarity: Rarity,
    ) -> Result<()> {
        instructions::setup::create_enemy(ctx, enemy_id, hero_id, reward_bps, min_wager, max_wager, max_rarity)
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

    pub fn take_turn(ctx: Context<TakeTurn>, mv: Move) -> Result<()> {
        instructions::battle::take_turn(ctx, mv)
    }

    pub fn start_pve(ctx: Context<StartPve>, wager: u64) -> Result<()> {
        instructions::battle::start_pve(ctx, wager)
    }

    pub fn commit_pve_turn(ctx: Context<CommitPveTurn>, mv: Move) -> Result<()> {
        instructions::battle::commit_pve_turn(ctx, mv)
    }

    pub fn resolve_pve_turn(ctx: Context<ResolvePveTurn>) -> Result<()> {
        instructions::battle::resolve_pve_turn(ctx)
    }

    pub fn claim_timeout(ctx: Context<ClaimTimeout>) -> Result<()> {
        instructions::battle::claim_timeout(ctx)
    }
}
