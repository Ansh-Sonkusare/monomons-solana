pub const BPS: u64 = 10_000;
pub const MAX_FEE_BPS: u16 = 2_000;
/// Share of every rake that is burned; the rest goes to the season vault.
pub const RAKE_BURN_BPS: u16 = 6_000;
pub const MONO_DECIMALS: u8 = 6;
pub const MONO_UNIT: u64 = 1_000_000;
/// Length of a Stardust period (PvE cap, missions): 30 days.
pub const MONTH: i64 = 30 * 86_400;
/// Stardust `claim_missions` pays once per `MONTH` period.
pub const MISSIONS_GRANT: u64 = 200 * MONO_UNIT;
/// Shards `fuse` pays per burned copy (3★, 4★, 5★) until the admin retunes it with `set_fuse_reward`.
pub const FUSE_REWARD: [u16; 3] = [9, 28, 280];
