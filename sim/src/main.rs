use monomons::combat::{self, Move};
use monomons::gacha::roll_stats;
use monomons::state::*;
use anchor_lang::prelude::Pubkey;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn value(&mut self) -> [u8; 32] {
        let mut v = [0u8; 32];
        for c in v.chunks_mut(8) { c.copy_from_slice(&self.next().to_le_bytes()); }
        v
    }
}

fn battle(hp: [u16; 2], to_move: u8) -> Battle {
    Battle { mode: Mode::Pve, status: Status::Active, challenger: Pubkey::default(), challenger_char: Pubkey::default(),
        opponent: Pubkey::default(), opponent_char: Pubkey::default(), target: None, enemy: Pubkey::default(), wager: 0,
        hp, special_used: [false; 2], guarding: [false; 2], to_move, turn: 0, deadline_slot: 0, pending_move: 0,
        pending_randomness: Pubkey::default(), winner: 0, bump: 0 }
}

/// Player strategies: 0 = special first then attack, 1 = attack until enemy hp low then special, 2 = guard when enemy special unused & own hp low.
fn pick(b: &Battle, strat: u8, s: &[Stats; 2]) -> Move {
    let special = !b.special_used[0];
    match strat {
        0 => if special { Move::Special } else { Move::Attack },
        1 => {
            let sp_dmg = (2 * s[0].atk).saturating_sub(s[1].def / 2).max(1);
            if special && b.hp[1] <= sp_dmg { Move::Special } else if special && b.hp[1] <= 2 * sp_dmg { Move::Special } else { Move::Attack }
        }
        _ => {
            if special { Move::Special }
            else if !b.special_used[1] && b.hp[0] < s[0].hp / 2 && !b.guarding[0] { Move::Guard } else { Move::Attack }
        }
    }
}

fn fight(rng: &mut Rng, player: Stats, enemy: Stats, strat: u8) -> bool {
    let s = [player, enemy];
    let mut b = battle([player.hp, enemy.hp], combat::first_mover(&player, &enemy));
    loop {
        let pm = pick(&b, strat, &s);
        let em = combat::enemy_move(&rng.value(), b.special_used[1]);
        let order = if b.to_move == 0 { [(0u8, pm), (1, em)] } else { [(1, em), (0, pm)] };
        for (side, mv) in order {
            combat::apply(&mut b, &s, side, mv).unwrap();
            if let Some(w) = combat::winner(&b) { return w == 0; }
        }
    }
}

fn win_rate(rng: &mut Rng, tier: usize, e: Stats, n: u32) -> f64 {
    (0..3u8)
        .map(|strat| {
            let wins = (0..n).filter(|_| { let p = roll_stats(tier, &rng.value()); fight(rng, p, e, strat) }).count();
            wins as f64 / n as f64
        })
        .fold(0.0, f64::max)
}

/// For each tier cap, finds enemy stats the capped tier beats about half the time with its best
/// strategy, then the reward that leaves the vault a 10% edge against that tier.
fn main() {
    let mut rng = Rng(42);
    let ranges = &monomons::constants::STAT_RANGES;
    println!("cap  enemy hp/atk/def/spd   win%  by tier (C R E L)          reward_bps (10% edge)");
    for cap in 0..4 {
        let r = &ranges[cap];
        let mut best: Option<(f64, Stats)> = None;
        for hp in (r.hp.0..=r.hp.1 + 20).step_by(5) {
            for atk in r.atk.0..=r.atk.1 + 2 {
                let e = Stats { hp, atk, def: (r.def.0 + r.def.1) / 2, spd: (r.spd.0 + r.spd.1) / 2 };
                let p = win_rate(&mut rng, cap, e, 600);
                let d = (p - 0.5).abs();
                if best.map_or(true, |(bd, _)| d < bd) { best = Some((d, e)); }
            }
        }
        let e = best.unwrap().1;
        let rates: Vec<f64> = (0..4).map(|t| win_rate(&mut rng, t, e, 10_000)).collect();
        let p = rates[cap];
        let reward = (((1.0 - p) - 0.10) / p * 10_000.0).floor().max(0.0);
        println!("{cap:<4} {:>3}/{:>2}/{:>2}/{:>2}            {:>5.1}  {:.2} {:.2} {:.2} {:.2}   {reward:.0}",
            e.hp, e.atk, e.def, e.spd, p * 100.0, rates[0], rates[1], rates[2], rates[3]);
    }
}
