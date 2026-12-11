use crate::state::Stats;

pub const BPS: u64 = 10_000;
pub const MAX_FEE_BPS: u16 = 2_000;
pub const MONO_DECIMALS: u8 = 6;
pub const MONO_UNIT: u64 = 1_000_000;

/// Inclusive (min, max) stat ranges per tier, Common to Legendary. Balance tuning lives here.
pub struct StatRange {
    pub hp: (u16, u16),
    pub atk: (u16, u16),
    pub def: (u16, u16),
    pub spd: (u16, u16),
}

pub const STAT_RANGES: [StatRange; 4] = [
    StatRange { hp: (80, 100), atk: (10, 14), def: (8, 12), spd: (8, 12) },
    StatRange { hp: (95, 115), atk: (13, 17), def: (10, 14), spd: (10, 14) },
    StatRange { hp: (110, 130), atk: (16, 20), def: (12, 16), spd: (12, 16) },
    StatRange { hp: (125, 150), atk: (19, 24), def: (14, 19), spd: (14, 19) },
];

impl StatRange {
    pub fn contains(&self, s: &Stats) -> bool {
        let within = |v: u16, (lo, hi): (u16, u16)| lo <= v && v <= hi;
        within(s.hp, self.hp) && within(s.atk, self.atk) && within(s.def, self.def) && within(s.spd, self.spd)
    }
}
