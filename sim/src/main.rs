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

fn main() {
    let enemies = [
        ("Slime", Stats { hp: 90, atk: 12, def: 10, spd: 10 }),
        ("Golem", Stats { hp: 130, atk: 17, def: 15, spd: 11 }),
        ("Wyrm", Stats { hp: 150, atk: 22, def: 18, spd: 17 }),
    ];
    let mut rng = Rng(42);
    println!("win rate of the best of 3 strategies, 10,000 battles per cell");
    println!("{:<8} {:>8} {:>8} {:>8} {:>8}", "enemy", "Common", "Rare", "Epic", "Legend");
    for (name, e) in enemies {
        let mut row = vec![];
        for tier in 0..4 {
            let mut best = 0f64;
            for strat in 0..3 {
                let mut wins = 0;
                for _ in 0..10_000 {
                    let p = roll_stats(tier, &rng.value());
                    if fight(&mut rng, p, e, strat) { wins += 1; }
                }
                best = best.max(wins as f64 / 10_000.0);
            }
            row.push(best);
        }
        println!("{:<8} {:>8.3} {:>8.3} {:>8.3} {:>8.3}", name, row[0], row[1], row[2], row[3]);
        // break-even reward: p*r = (1-p)  => r = (1-p)/p ; house edge 10% => p*r - (1-p) = -0.10
        let pmax = row.iter().cloned().fold(0., f64::max);
        let r = ((1.0 - pmax) - 0.10) / pmax;
        println!("         best-case p={pmax:.3}: reward_bps for a 10% house edge vs the best tier = {:.0}", (r * 10_000.0).max(0.0));
    }
}
