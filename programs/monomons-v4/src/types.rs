//! Shared v4 data types. Shapes follow docs/DESIGN-v4.md section 2.
use anchor_lang::prelude::*;

pub use crate::state::Stats;

/// What a pull is paid with. Stardust and MONO share base units: a pull costs `banner.price` of either.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Currency {
    Mono,
    Stardust,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, InitSpace)]
pub enum Rarity {
    Three,
    Four,
    Five,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum Who {
    Me,
    Foe,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum BuffStat {
    Atk,
    Def,
}

/// Closed set of ability primitives. Each variant has a fixed target unless it carries `Who`.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum Effect {
    None,
    /// Foe: atk·pct/100 − def·(1 − pierce)/2, min 1. Shield absorbs first, guard halves it.
    /// Lifesteal heals the actor by a share of the HP actually removed.
    Damage { pct_atk: u16, pierce_bps: u16, lifesteal_bps: u16 },
    /// Foe: atk·pct/100 at the start of each of its turns, ignoring DEF, guard and shield.
    Dot { pct_atk: u16, turns: u8 },
    /// Self.
    Heal { pct_max_hp: u8 },
    /// Self; total shield capped at max_hp / 2.
    Shield { pct_max_hp: u8 },
    /// Foe skips its next turn, then gets one turn of stun immunity.
    Stun { turns: u8 },
    Modify { target: Who, stat: BuffStat, bps: i16, turns: u8 },
    Energy { target: Who, amount: i8 },
    /// Self: drop DoT, stun and negative mods.
    Cleanse,
    /// Self: act again, never from an extra turn.
    ExtraTurn,
    /// Foe: shield = 0.
    DispelShield,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub struct Ability {
    pub cooldown: u8,
    pub cost: u8,
    pub effects: [Effect; 3],
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub struct Kit {
    pub basic: Ability,
    pub skill: Ability,
    pub burst: Ability,
}

/// Which base stat a constellation `Bonus::Stat` raises.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum StatKind {
    Atk,
    Def,
    Hp,
    Spd,
}

/// One constellation level's bonus (docs/DESIGN-v4-arena.md, "Duplicates"). A Character at level N
/// gets the first N of its hero's six.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum Bonus {
    /// `+bps` of the base stat, rounded up so a small stat still moves.
    Stat { stat: StatKind, bps: u16 },
    /// Skill cooldown -1 (never below 1).
    Cooldown,
    /// Burst energy cost -n (never below `MIN_BURST_COST`).
    EnergyCost { amount: u8 },
    /// `+bps` on every Damage, Dot, Heal and Shield percentage in the kit.
    EffectPct { bps: u16 },
}

pub const MAX_CONSTELLATION: u8 = 6;
pub const MIN_BURST_COST: u8 = 20;

pub const MAX_SLOTS: usize = 16;

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, Default, InitSpace)]
pub struct HeroSlot {
    pub hero_id: u16,
    pub rarity: RarityByte,
    pub supply: u32,
    pub minted: u32,
    /// Copies destroyed by `ascend`. `minted` keeps counting them, so circulating = minted - burned.
    pub burned: u32,
}
/// Rarity stored as a byte in slots (0 = 3★, 1 = 4★, 2 = 5★) so a zeroed slot array is valid.
pub type RarityByte = u8;

impl HeroSlot {
    pub fn left(&self) -> u32 {
        self.supply - self.minted
    }
    pub fn circulating(&self) -> u32 {
        self.minted - self.burned
    }
}

/// Per (player, banner) pity track.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, Default, InitSpace)]
pub struct PityTrack {
    /// Pulls since the last 5★ awarded, 0..=the banner's `hard5`.
    pub since_five: u8,
    /// Pulls since the last 4★-or-better awarded, 0..=HARD_FOUR.
    pub since_four: u8,
    /// The last 5★ was not the featured hero.
    pub guaranteed: bool,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum Move {
    Basic,
    Skill,
    Burst,
    Guard,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, Default, InitSpace)]
pub struct Mod {
    pub bps: i16,
    pub turns: u8,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, Default, InitSpace)]
pub struct HeroState {
    pub hp: u16,
    pub shield: u16,
    pub energy: u8,
    pub skill_cd: u8,
    pub stun: u8,
    pub stun_immune: bool,
    pub guarding: bool,
    pub dot_dmg: u16,
    pub dot_turns: u8,
    pub atk: Mod,
    pub def: Mod,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, Default, InitSpace)]
pub struct Duel {
    pub sides: [HeroState; 2],
    pub to_move: u8,
    pub in_extra_turn: bool,
    /// Actions taken so far; the battle is decided on HP% at MAX_TURNS.
    pub turns: u16,
}

/// A banner's 5★ pity curve, 4★ base rate and featured share. The 4★ soft and hard pity are global.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub struct Odds {
    pub base5_bps: u16,
    /// From this pull count on, each pull adds `step5_bps` to the 5★ rate.
    pub soft5: u8,
    pub step5_bps: u16,
    /// This pull count is a guaranteed 5★.
    pub hard5: u8,
    pub base4_bps: u16,
    /// Chance a 5★ is the featured hero when not guaranteed: 5,000 is a 50/50, 10,000 always featured.
    pub featured_bps: u16,
}

impl Odds {
    /// The main-banner curve (DESIGN-v4 section 5): 0.6%, soft pity 74, hard 90, 50/50.
    pub const MAIN: Odds = Odds { base5_bps: 60, soft5: 74, step5_bps: 600, hard5: 90, base4_bps: 510, featured_bps: 5_000 };

    pub fn valid(&self) -> bool {
        self.base5_bps > 0
            && u32::from(self.base5_bps) + u32::from(self.base4_bps) <= 10_000
            && (1..=self.hard5).contains(&self.soft5)
            && self.featured_bps <= 10_000
    }
}

pub const SOFT_FOUR: u8 = 9;
pub const STEP_FOUR_BPS: u16 = 5_100;
pub const HARD_FOUR: u8 = 10;
pub const MULTI: u8 = 10;

// Combat tuning.
pub const ENERGY_MAX: u8 = 100;
pub const GAIN_BASIC: u8 = 20;
pub const GAIN_SKILL: u8 = 30;
pub const GAIN_GUARD: u8 = 15;
pub const GAIN_HIT: u8 = 10;
pub const MAX_TURNS: u16 = 120;
/// Arena turns (two actions each), the same liveness bound as the Duel's 120 actions.
pub const ARENA_MAX_TURNS: u16 = 60;

// ---------- Arena (docs/DESIGN-v4-arena.md section 1) ----------

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum Element {
    Fire,
    Water,
    Wind,
    Earth,
    Light,
    Shadow,
}

/// Attacker element (row) vs defender element (column), in bps. Applied to Damage only; DoT stays neutral.
/// Cycle: Water > Fire > Wind > Earth > Water. Light and Shadow hit each other super-effectively.
pub const CHART: [[u16; 6]; 6] = [
    //  Fire   Water   Wind    Earth   Light   Shadow
    [10_000, 7_500, 15_000, 10_000, 10_000, 10_000], // Fire
    [15_000, 10_000, 10_000, 7_500, 10_000, 10_000], // Water
    [7_500, 10_000, 10_000, 15_000, 10_000, 10_000], // Wind
    [10_000, 15_000, 7_500, 10_000, 10_000, 10_000], // Earth
    [10_000, 10_000, 10_000, 10_000, 10_000, 15_000], // Light
    [10_000, 10_000, 10_000, 10_000, 15_000, 10_000], // Shadow
];

pub const TEAM: usize = 3;
/// A bring is 3 to 6 owned characters; a team is 3 of them.
pub const BRING_MIN: usize = 3;
pub const BRING_MAX: usize = 6;
/// Team cost cap: 5★ = 3, 4★ = 2, 3★ = 1.
pub const COST_CAP: u8 = 7;
/// Chess clock (docs/DESIGN-v4-arena.md section 3): free slots per commit, then the bank.
pub const FREE_SLOTS: u64 = 25;
pub const BANK_SLOTS: u32 = 750;
/// A reveal phase is a fixed window.
pub const REVEAL_SLOTS: u64 = 75;

/// Frozen hero data copied into a match at team lock. HeroDef is frozen, so the copy can't drift.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub struct Snap {
    pub hero_id: u16,
    pub element: Element,
    pub stats: Stats,
    pub kit: Kit,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum Action {
    Use(Move),
    /// Team slot 0..TEAM.
    Switch(u8),
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, Default, InitSpace)]
pub struct Field {
    /// hp 0 = fainted.
    pub team: [[HeroState; TEAM]; 2],
    pub active: [u8; 2],
    /// Set by `Effect::ExtraTurn` ("Quick"); consumed by the side's next action.
    pub quick: [bool; 2],
    pub turn: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Continue,
    /// Which sides' actives fainted with backups left.
    Replace([bool; 2]),
    Win(u8),
    Draw,
}

/// A team choice from the player's own bring, committed blind. `picks[0]` leads.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub struct Pick {
    /// The opponent's hero id to ban: if it is one of their picks, their reserve takes its slot.
    pub ban: u16,
    /// Indices into the player's own bring.
    pub picks: [u8; TEAM],
    /// Required when the bring has a fourth hero, absent otherwise.
    pub reserve: Option<u8>,
}
