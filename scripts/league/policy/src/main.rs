//! Bot brains for the ranked league, on the program's own arena code compiled for the host.
//! One request per stdin line, one reply per stdout line (hex for account bytes):
//!   heroes <herodef_hex>...                                       -> ok <n>
//!   pick <policy> <side> <seed> <match_key> <salt_hex> <match_hex> -> <borsh(Pick)_hex> <commitment_hex>
//!   turn <policy> <side> <seed> <match_key> <salt_hex> <match_hex> -> <borsh(Action)_hex> <commitment_hex>
//!   replace <policy> <side> <seed> <match_hex>                     -> <slot>
//!   partner <slot> <profile_hex> <queue_hex|-> <below_hex|-> <above_hex|-> -> <opponent> | none
//!   pair <slot> <queue_hex> <below_hex|-> <above_hex|->          -> <a> <b> | none
//!   tier <rating>                                                 -> <0..5>
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::str::FromStr;

use anchor_lang::{prelude::Pubkey, AccountDeserialize, AnchorSerialize};
use monomons_v4::{
    arena::{self, can_switch, legal, new_field, replace, resolve_turn, Snaps},
    commit::{apply_ban, commitment, pick_valid},
    constellation::{effective_kit, effective_stats},
    ranked::{choose_pair, partner},
    rating,
    state::{HeroDef, Match, Phase, QEntry, Queue, RankedProfile},
    types::*,
};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Policy {
    Random,
    Greedy,
    Smart,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}
fn borsh<T: AnchorSerialize>(v: &T) -> Vec<u8> {
    let mut out = vec![];
    v.serialize(&mut out).unwrap();
    out
}

const MOVES: [Move; 4] = [Move::Basic, Move::Skill, Move::Burst, Move::Guard];

fn actions(f: &Field, s: &Snaps, side: usize) -> Vec<Action> {
    let mut v: Vec<Action> = if arena::active(f, side).hp == 0 {
        vec![]
    } else {
        MOVES.iter().map(|m| Action::Use(*m)).filter(|a| legal(f, s, side, *a)).collect()
    };
    v.extend((0..TEAM as u8).filter(|&i| can_switch(f, side, i)).map(Action::Switch));
    v
}

fn foe_hp(f: &Field, side: usize) -> u32 {
    f.team[1 - side].iter().map(|h| u32::from(h.hp)).sum()
}

/// Greedy: the move that takes the most foe HP this turn (type chart included, since the real
/// resolver runs it) if the foe answers with Basic. Never switches unless it must.
fn greedy(f: &Field, s: &Snaps, side: usize) -> Action {
    let mine = actions(f, s, side);
    let uses: Vec<Action> = mine.iter().copied().filter(|a| matches!(a, Action::Use(m) if *m != Move::Guard)).collect();
    if uses.is_empty() {
        return best_replacement(f, s, side).map(Action::Switch).unwrap_or(mine[0]);
    }
    let before = foe_hp(f, side);
    let foe = if arena::active(f, 1 - side).hp == 0 { Action::Switch(first_live(f, 1 - side)) } else { Action::Use(Move::Basic) };
    // `>=`: later in MOVES (Burst over Skill over Basic) wins a tie, so free resources get spent.
    let mut best = (0u32, uses[0]);
    for a in &uses {
        let mut g = *f;
        let mut acts = [foe; 2];
        acts[side] = *a;
        resolve_turn(&mut g, s, acts, false);
        let dealt = before.saturating_sub(foe_hp(&g, side));
        if dealt >= best.0 {
            best = (dealt, *a);
        }
    }
    best.1
}

fn first_live(f: &Field, side: usize) -> u8 {
    (0..TEAM as u8).find(|&i| f.team[side][i as usize].hp > 0).unwrap_or(0)
}

/// The live backup with the best type matchup into the foe's active, then the most HP.
fn best_replacement(f: &Field, s: &Snaps, side: usize) -> Option<u8> {
    let foe = s[1 - side][f.active[1 - side] as usize].element as usize;
    (0..TEAM as u8).filter(|&i| can_switch(f, side, i)).max_by_key(|&i| {
        let me = s[side][i as usize];
        (CHART[me.element as usize][foe], f.team[side][i as usize].hp)
    })
}

/// Plays both sides greedily from `f` to the end (or `turns` more turns) and scores it for `side`:
/// a win is +1, a loss -1, an unfinished game its HP-share difference.
fn rollout(mut f: Field, s: &Snaps, side: usize, turns: u16) -> f64 {
    for t in 0..turns {
        let both_down = (0..2).all(|i| arena::active(&f, i).hp == 0);
        if both_down {
            for i in 0..2 {
                let slot = best_replacement(&f, s, i).unwrap_or(0);
                replace(&mut f, i, slot);
            }
            continue;
        }
        let acts = [greedy(&f, s, 0), greedy(&f, s, 1)];
        match resolve_turn(&mut f, s, acts, t % 2 == 1) {
            Outcome::Win(w) => return if usize::from(w) == side { 1.0 } else { -1.0 },
            Outcome::Draw => return 0.0,
            Outcome::Replace(down) => {
                for (i, d) in down.into_iter().enumerate() {
                    if d && !(0..2).all(|j| arena::active(&f, j).hp == 0) {
                        let slot = best_replacement(&f, s, i).unwrap_or(0);
                        replace(&mut f, i, slot);
                    }
                }
            }
            Outcome::Continue => {}
        }
    }
    share(&f, s, side) - share(&f, s, 1 - side)
}

fn share(f: &Field, s: &Snaps, side: usize) -> f64 {
    let hp: u32 = f.team[side].iter().map(|h| u32::from(h.hp)).sum();
    let max: u32 = s[side].iter().map(|x| u32::from(x.stats.hp)).sum();
    f64::from(hp) / f64::from(max.max(1))
}

/// Smart: a one-turn search over every pair of its own and the foe's legal actions (both tie coins),
/// each leaf valued by a greedy-vs-greedy rollout. Picks the action with the best blend of average
/// and worst case over the foe's replies.
fn smart(f: &Field, s: &Snaps, side: usize) -> Action {
    let mine = actions(f, s, side);
    let theirs = actions(f, s, 1 - side);
    let mut best = (f64::MIN, mine[0]);
    for a in &mine {
        let mut vals = vec![];
        for b in &theirs {
            let mut v = 0.0;
            for coin in [false, true] {
                let mut g = *f;
                let mut acts = [*b; 2];
                acts[side] = *a;
                v += match resolve_turn(&mut g, s, acts, coin) {
                    Outcome::Win(w) => if usize::from(w) == side { 1.0 } else { -1.0 },
                    Outcome::Draw => 0.0,
                    Outcome::Replace(_) | Outcome::Continue => {
                        if (0..2).any(|i| arena::active(&g, i).hp == 0 && !(0..2).all(|j| arena::active(&g, j).hp == 0)) {
                            for i in 0..2 {
                                if arena::active(&g, i).hp == 0 {
                                    let slot = best_replacement(&g, s, i).unwrap_or(0);
                                    replace(&mut g, i, slot);
                                }
                            }
                        }
                        rollout(g, s, side, 40)
                    }
                } / 2.0;
            }
            vals.push(v);
        }
        let mean = vals.iter().sum::<f64>() / vals.len().max(1) as f64;
        let worst = vals.iter().copied().fold(f64::MAX, f64::min);
        let score = 0.6 * mean + 0.4 * worst;
        if score > best.0 {
            best = (score, *a);
        }
    }
    best.1
}

fn turn(p: Policy, f: &Field, s: &Snaps, side: usize, rng: &mut Rng) -> Action {
    match p {
        Policy::Random => {
            let v = actions(f, s, side);
            v[rng.below(v.len())]
        }
        Policy::Greedy => greedy(f, s, side),
        Policy::Smart => smart(f, s, side),
    }
}

fn replacement(p: Policy, f: &Field, s: &Snaps, side: usize, rng: &mut Rng) -> u8 {
    let live: Vec<u8> = (0..TEAM as u8).filter(|&i| can_switch(f, side, i)).collect();
    match p {
        Policy::Random => live[rng.below(live.len())],
        Policy::Greedy => best_replacement(f, s, side).unwrap_or(live[0]),
        Policy::Smart => *live
            .iter()
            .max_by(|&&x, &&y| {
                let v = |slot| {
                    let mut g = *f;
                    replace(&mut g, side, slot);
                    rollout(g, s, side, 40)
                };
                v(x).partial_cmp(&v(y)).unwrap()
            })
            .unwrap(),
    }
}

// ---------- picks ----------

type Bring = Vec<(u16, Rarity, Snap)>;

fn bring_of(m: &Match, side: usize, heroes: &HashMap<u16, HeroDef>) -> Bring {
    m.bring[side][..m.bring_len[side] as usize]
        .iter()
        .map(|b| {
            let h = &heroes[&b.hero_id];
            let stats = effective_stats(&h.stats, &h.constellations, b.constellation);
            let kit = effective_kit(&h.kit, &h.constellations, b.constellation);
            (h.hero_id, h.rarity, Snap { hero_id: h.hero_id, element: h.element, stats, kit })
        })
        .collect()
}

fn valid_picks(bring: &Bring) -> Vec<Pick> {
    let pool: Vec<(u16, Rarity)> = bring.iter().map(|h| (h.0, h.1)).collect();
    let n = bring.len() as u8;
    let reserves: Vec<Option<u8>> = if bring.len() > TEAM { (0..n).map(Some).collect() } else { vec![None] };
    let mut out = vec![];
    for a in 0..n {
        for b in 0..n {
            for c in 0..n {
                for r in &reserves {
                    let p = Pick { ban: 0, picks: [a, b, c], reserve: *r };
                    if pick_valid(&pool, &p) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn power(s: &Snap) -> u64 {
    u64::from(s.stats.hp) * u64::from(s.stats.atk + s.stats.def) * u64::from(s.stats.spd + 10)
}

/// Strongest team by summed power; the lead is the strongest, the reserve the strongest left.
fn greedy_pick(bring: &Bring, picks: &[Pick]) -> Pick {
    let key = |p: &Pick| {
        let team: u64 = p.picks.iter().map(|&i| power(&bring[i as usize].2)).sum();
        let lead = power(&bring[p.picks[0] as usize].2);
        let order = p.picks[1] < p.picks[2];
        let reserve = p.reserve.map_or(0, |r| power(&bring[r as usize].2));
        (team, lead, order, reserve)
    };
    *picks.iter().max_by_key(|p| key(p)).expect("loaners guarantee a valid pick")
}

fn strongest(bring: &Bring) -> u16 {
    bring.iter().max_by_key(|h| power(&h.2)).map_or(0, |h| h.0)
}

fn team(bring: &Bring, p: &Pick, ban: u16) -> [Snap; TEAM] {
    let ids: Vec<u16> = bring.iter().map(|h| h.0).collect();
    apply_ban(&ids, p, ban).map(|i| bring[i as usize].2)
}

/// Greedy-vs-greedy match value for `side`, averaged over both tie coins' parities.
fn simulate(s: &Snaps, side: usize) -> f64 {
    rollout(new_field(s), s, side, ARENA_MAX_TURNS)
}

fn pick(p: Policy, m: &Match, side: usize, heroes: &HashMap<u16, HeroDef>, rng: &mut Rng) -> Pick {
    let mine = bring_of(m, side, heroes);
    let theirs = bring_of(m, 1 - side, heroes);
    let options = valid_picks(&mine);
    match p {
        Policy::Random => Pick { ban: theirs[rng.below(theirs.len())].0, ..options[rng.below(options.len())] },
        Policy::Greedy => Pick { ban: strongest(&theirs), ..greedy_pick(&mine, &options) },
        Policy::Smart => {
            // Predict their greedy team, try each ban, and keep the pick and ban that simulate best.
            let their_options = valid_picks(&theirs);
            let their_pick = greedy_pick(&theirs, &their_options);
            let mut seen = vec![];
            let mut cands: Vec<Pick> = vec![];
            let mut sorted = options.clone();
            sorted.sort_by_key(|o| std::cmp::Reverse(o.picks.iter().map(|&i| power(&mine[i as usize].2)).sum::<u64>()));
            for o in sorted {
                let mut set = o.picks;
                set.sort();
                if !seen.contains(&(set, o.picks[0], o.reserve)) && cands.len() < 24 {
                    seen.push((set, o.picks[0], o.reserve));
                    cands.push(o);
                }
            }
            let my_ban_on_them = strongest(&mine);
            let mut best = (f64::MIN, cands[0], theirs[0].0);
            let bans: Vec<u16> = their_pick.picks.iter().map(|&i| theirs[i as usize].0).collect();
            for ban in bans {
                let foe = team(&theirs, &their_pick, ban);
                for c in &cands {
                    let me = team(&mine, c, my_ban_on_them);
                    let mut s = [[me[0]; TEAM]; 2];
                    s[side] = me;
                    s[1 - side] = foe;
                    let v = simulate(&s, side);
                    if v > best.0 {
                        best = (v, *c, ban);
                    }
                }
            }
            Pick { ban: best.2, ..best.1 }
        }
    }
}

fn snaps_field(m: &Match) -> (Field, Snaps) {
    (m.field, m.snaps)
}

fn main() {
    let mut heroes: HashMap<u16, HeroDef> = HashMap::new();
    let stdin = io::stdin();
    let mut out = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.unwrap();
        let w: Vec<&str> = line.split_whitespace().collect();
        let policy = |s: &str| match s {
            "random" => Policy::Random,
            "greedy" => Policy::Greedy,
            "smart" => Policy::Smart,
            other => panic!("policy {other}"),
        };
        let load = |s: &str| Match::try_deserialize(&mut unhex(s).as_slice()).expect("match account");
        let reply = match w.first().copied() {
            Some("heroes") => {
                for h in &w[1..] {
                    let d = HeroDef::try_deserialize(&mut unhex(h).as_slice()).expect("hero account");
                    heroes.insert(d.hero_id, d);
                }
                format!("ok {}", heroes.len())
            }
            Some(op @ ("pick" | "turn")) => {
                let (p, side, mut rng) = (policy(w[1]), w[2].parse::<usize>().unwrap(), Rng(w[3].parse().unwrap()));
                let key = Pubkey::from_str(w[4]).unwrap();
                let salt: [u8; 32] = unhex(w[5]).try_into().unwrap();
                let m = load(w[6]);
                let payload = if op == "pick" {
                    borsh(&pick(p, &m, side, &heroes, &mut rng))
                } else {
                    let (f, s) = snaps_field(&m);
                    borsh(&turn(p, &f, &s, side, &mut rng))
                };
                let raw = RawPayload(payload.clone());
                let h = commitment(&monomons_v4::ID, &key, &m.rules_hash, m.round, side as u8, &raw, &salt);
                format!("{} {}", hex(&payload), hex(&h))
            }
            Some("replace") => {
                let (p, side, mut rng) = (policy(w[1]), w[2].parse::<usize>().unwrap(), Rng(w[3].parse().unwrap()));
                let m = load(w[4]);
                assert!(m.phase == Phase::Replace);
                let (f, s) = snaps_field(&m);
                replacement(p, &f, &s, side, &mut rng).to_string()
            }
            Some(op @ ("partner" | "pair")) => {
                let slot: u64 = w[1].parse().unwrap();
                let rest = if op == "partner" { &w[3..6] } else { &w[2..5] };
                let pools: Vec<Vec<QEntry>> = rest
                    .iter()
                    .map(|s| if *s == "-" { vec![] } else { Queue::try_deserialize(&mut unhex(s).as_slice()).expect("queue account").entries })
                    .collect();
                let pools = [&pools[0][..], &pools[1][..], &pools[2][..]];
                if op == "partner" {
                    let p = RankedProfile::try_deserialize(&mut unhex(w[2]).as_slice()).expect("profile account");
                    let me = QEntry { player: p.player, recent: p.recent, since_slot: slot, ..QEntry::default() };
                    partner(&me, pools, slot).map_or("none".into(), |(q, i)| pools[q][i].player.to_string())
                } else {
                    choose_pair(pools, slot).map_or("none".into(), |(a, (q, b))| format!("{} {}", pools[0][a].player, pools[q][b].player))
                }
            }
            Some("tier") => (rating::tier(w[1].parse().unwrap()) as u8).to_string(),
            _ => "error".into(),
        };
        writeln!(out, "{reply}").unwrap();
        out.flush().unwrap();
    }
}

/// Already-borsh bytes, serialized as themselves, so the commitment hashes exactly what is revealed.
struct RawPayload(Vec<u8>);
impl AnchorSerialize for RawPayload {
    fn serialize<W: Write>(&self, writer: &mut W) -> io::Result<()> {
        writer.write_all(&self.0)
    }
}
