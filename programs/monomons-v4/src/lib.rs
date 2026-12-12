use anchor_lang::prelude::*;

pub mod arena;
pub mod combat;
pub mod commit;
pub mod constellation;
pub mod constants;
pub mod errors;
pub mod gacha;
pub mod instructions;
pub mod randomness;
pub mod ranked;
pub mod rating;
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

    #[allow(clippy::too_many_arguments)]
    pub fn initialize(
        ctx: Context<Initialize>,
        mono_price: u64,
        starter_grant: u64,
        resale_fee_bps: u16,
        turn_timeout_slots: u64,
        pve_cap: u64,
        tables: [Table; TABLES],
        rake_cap: u64,
    ) -> Result<()> {
        instructions::setup::initialize(ctx, mono_price, starter_grant, resale_fee_bps, turn_timeout_slots, pve_cap, tables, rake_cap)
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

    pub fn fuse(ctx: Context<Fuse>) -> Result<()> {
        instructions::ascend::fuse(ctx)
    }

    pub fn set_fuse_reward(ctx: Context<SetFuseReward>, reward: [u16; 3]) -> Result<()> {
        instructions::setup::set_fuse_reward(ctx, reward)
    }

    pub fn register<'info>(ctx: Context<'info, Register<'info>>) -> Result<()> {
        instructions::wallet::register(ctx)
    }

    pub fn buy_mono(ctx: Context<BuyMono>, amount: u64) -> Result<()> {
        instructions::wallet::buy_mono(ctx, amount)
    }

    pub fn pull(ctx: Context<PullCtx>, count: u8, pay: Currency) -> Result<()> {
        instructions::pull::pull(ctx, count, pay)
    }

    pub fn claim_missions(ctx: Context<ClaimMissions>) -> Result<()> {
        instructions::wallet::claim_missions(ctx)
    }

    pub fn create_cosmetic(ctx: Context<CreateCosmetic>, id: u8, price_mono: u64, price_shards: u64) -> Result<()> {
        instructions::shop::create_cosmetic(ctx, id, price_mono, price_shards)
    }

    pub fn buy_cosmetic(ctx: Context<BuyCosmetic>, with_shards: bool) -> Result<()> {
        instructions::shop::buy_cosmetic(ctx, with_shards)
    }

    pub fn pay_season_rewards<'info>(ctx: Context<'info, PaySeasonRewards<'info>>) -> Result<()> {
        instructions::shop::pay_season_rewards(ctx)
    }

    pub fn reveal<'info>(ctx: Context<'info, Reveal<'info>>) -> Result<()> {
        instructions::pull::reveal(ctx)
    }

    pub fn forfeit_pull(ctx: Context<ForfeitPull>) -> Result<()> {
        instructions::pull::forfeit_pull(ctx)
    }

    pub fn reroll_pull(ctx: Context<RerollPull>) -> Result<()> {
        instructions::pull::reroll_pull(ctx)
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
        reward: u64,
        max_rarity: Rarity,
    ) -> Result<()> {
        instructions::setup::create_enemy(ctx, enemy_id, hero_id, reward, max_rarity)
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

    pub fn start_pve(ctx: Context<StartPve>) -> Result<()> {
        instructions::battle::start_pve(ctx)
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

    pub fn create_match<'info>(
        ctx: Context<'info, CreateMatch<'info>>,
        nonce: u64,
        opponent: Pubkey,
        session: Pubkey,
        stake: u64,
    ) -> Result<()> {
        instructions::arena_match::create_match(ctx, nonce, opponent, session, stake)
    }

    pub fn join_match<'info>(ctx: Context<'info, JoinMatch<'info>>, session: Pubkey) -> Result<()> {
        instructions::arena_match::join_match(ctx, session)
    }

    pub fn cancel_match<'info>(ctx: Context<'info, CancelMatch<'info>>) -> Result<()> {
        instructions::arena_match::cancel_match(ctx)
    }

    pub fn close_match<'info>(ctx: Context<'info, CloseMatch<'info>>) -> Result<()> {
        instructions::arena_match::close_match(ctx)
    }

    pub fn commit(ctx: Context<Play>, hash: [u8; 32]) -> Result<()> {
        instructions::arena_match::commit(ctx, hash)
    }

    pub fn reveal_pick<'info>(ctx: Context<'info, Play<'info>>, pick: Pick, salt: [u8; 32]) -> Result<()> {
        instructions::arena_match::reveal_pick(ctx, pick, salt)
    }

    pub fn reveal_turn(ctx: Context<Play>, action: Action, salt: [u8; 32]) -> Result<()> {
        instructions::arena_match::reveal_turn(ctx, action, salt)
    }

    pub fn choose_replacement(ctx: Context<Play>, slot_index: u8) -> Result<()> {
        instructions::arena_match::choose_replacement(ctx, slot_index)
    }

    pub fn claim_match_timeout(ctx: Context<Play>) -> Result<()> {
        instructions::arena_match::claim_match_timeout(ctx)
    }

    pub fn create_season(ctx: Context<CreateSeason>, id: u16, start_ts: i64, end_ts: i64) -> Result<()> {
        instructions::ranked::create_season(ctx, id, start_ts, end_ts)
    }

    pub fn create_profile(ctx: Context<CreateProfile>) -> Result<()> {
        instructions::ranked::create_profile(ctx)
    }

    pub fn join_queue<'info>(ctx: Context<'info, JoinQueue<'info>>, bucket_id: u8, session: Pubkey) -> Result<()> {
        instructions::ranked::join_queue(ctx, bucket_id, session)
    }

    pub fn leave_queue<'info>(ctx: Context<'info, LeaveQueue<'info>>, player: Pubkey) -> Result<()> {
        instructions::ranked::leave_queue(ctx, player)
    }

    pub fn pair_queue<'info>(ctx: Context<'info, PairQueue<'info>>) -> Result<()> {
        instructions::ranked::pair_queue(ctx)
    }

    pub fn rate_match(ctx: Context<RateMatch>) -> Result<()> {
        instructions::ranked::rate_match(ctx)
    }

    pub fn claim_username(ctx: Context<ClaimUsername>, name: String) -> Result<()> {
        instructions::username::claim_username(ctx, name)
    }

    pub fn release_username(ctx: Context<ReleaseUsername>) -> Result<()> {
        instructions::username::release_username(ctx)
    }
}
