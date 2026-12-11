//! Shared v4 data types. Shapes follow docs/DESIGN-v4.md section 2.
use anchor_lang::prelude::*;

pub use crate::state::Stats;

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
    /// Pulls since the last 5★ awarded, 0..=HARD_FIVE.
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
pub struct SideState {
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
    pub sides: [SideState; 2],
    pub to_move: u8,
    pub in_extra_turn: bool,
    /// Actions taken so far; the battle is decided on HP% at MAX_TURNS.
    pub turns: u16,
}

// Pity curve (DESIGN-v4 section 5).
pub const BASE_FIVE_BPS: u16 = 60;
pub const SOFT_FIVE: u8 = 74;
pub const STEP_FIVE_BPS: u16 = 600;
pub const HARD_FIVE: u8 = 90;
pub const BASE_FOUR_BPS: u16 = 510;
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
