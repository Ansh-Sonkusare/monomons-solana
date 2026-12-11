//! Commit-reveal, the tie coin, the transcript and team rules. docs/DESIGN-v4-arena.md sections 2 and 5.
use anchor_lang::prelude::*;
use solana_sha256_hasher::hashv;

use crate::types::*;

pub const DOMAIN: &[u8] = b"monomons:arena:v1";

fn borsh<T: AnchorSerialize>(v: &T) -> Vec<u8> {
    let mut out = Vec::new();
    v.serialize(&mut out).expect("serializing into a Vec cannot fail");
    out
}

/// sha256(DOMAIN || program_id || match || rules_hash || round u16 LE || side u8 || borsh(payload) || salt).
/// `round` counts commit-reveal rounds in the match, so no two rounds share a (match, round, side).
pub fn commitment<T: AnchorSerialize>(
    program_id: &Pubkey,
    match_key: &Pubkey,
    rules_hash: &[u8; 32],
    round: u16,
    side: u8,
    payload: &T,
    salt: &[u8; 32],
) -> [u8; 32] {
    hashv(&[
        DOMAIN,
        program_id.as_ref(),
        match_key.as_ref(),
        rules_hash,
        &round.to_le_bytes(),
        &[side],
        &borsh(payload),
        salt,
    ])
    .to_bytes()
}

/// The speed-tie coin: neither side knows the other's salt before both commit.
pub fn coin(salts: &[[u8; 32]; 2], round: u16) -> bool {
    hashv(&[&salts[0], &salts[1], &round.to_le_bytes()]).to_bytes()[0] & 1 == 1
}

/// sha256(prev || round u16 LE || borsh(revealed[0]) || borsh(revealed[1]) || salt0 || salt1). A one-sided
/// replacement folds `None` and a zero salt for the side that did not act.
pub fn fold_transcript(prev: &[u8; 32], round: u16, revealed: &[Option<Action>; 2], salts: &[[u8; 32]; 2]) -> [u8; 32] {
    hashv(&[prev, &round.to_le_bytes(), &borsh(&revealed[0]), &borsh(&revealed[1]), &salts[0], &salts[1]]).to_bytes()
}

/// Pins every number `resolve_turn` and the team rules read, so an in-flight match can't change rules.
pub fn rules_hash() -> [u8; 32] {
    let chart: Vec<u8> = CHART.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    let costs = [cost(Rarity::Three), cost(Rarity::Four), cost(Rarity::Five), COST_CAP];
    let gains = [ENERGY_MAX, GAIN_BASIC, GAIN_SKILL, GAIN_GUARD, GAIN_HIT, TEAM as u8, BRING_MIN as u8, BRING_MAX as u8];
    hashv(&[
        DOMAIN,
        &chart,
        &costs,
        &gains,
        &ARENA_MAX_TURNS.to_le_bytes(),
        &FREE_SLOTS.to_le_bytes(),
        &BANK_SLOTS.to_le_bytes(),
        &REVEAL_SLOTS.to_le_bytes(),
    ])
    .to_bytes()
}

pub fn cost(r: Rarity) -> u8 {
    match r {
        Rarity::Three => 1,
        Rarity::Four => 2,
        Rarity::Five => 3,
    }
}

/// `bring` is (hero_id, rarity) per brought character. Picks and reserve index into it, name distinct
/// heroes, cost at most `COST_CAP`, and the reserve is no rarer than the commonest pick, so it can always
/// replace a banned pick under the cap.
pub fn pick_valid(bring: &[(u16, Rarity)], p: &Pick) -> bool {
    if p.reserve.is_some() != (bring.len() > TEAM) {
        return false;
    }
    let mut idx = p.picks.to_vec();
    idx.extend(p.reserve);
    if idx.iter().any(|&i| i as usize >= bring.len()) {
        return false;
    }
    let ids: Vec<u16> = idx.iter().map(|&i| bring[i as usize].0).collect();
    if (1..ids.len()).any(|j| ids[..j].contains(&ids[j])) {
        return false;
    }
    let rarities = p.picks.map(|i| bring[i as usize].1);
    let total: u8 = rarities.iter().map(|r| cost(*r)).sum();
    let weakest = rarities.iter().min().copied();
    total <= COST_CAP && p.reserve.is_none_or(|r| Some(bring[r as usize].1) <= weakest)
}

/// The final team as bring indices: the pick the opponent banned is replaced by the reserve.
pub fn apply_ban(bring_ids: &[u16], p: &Pick, opponent_ban: u16) -> [u8; TEAM] {
    p.picks.map(|i| match p.reserve {
        Some(r) if bring_ids[i as usize] == opponent_ban => r,
        _ => i,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Rarity::*;

    fn key(b: u8) -> Pubkey {
        Pubkey::new_from_array([b; 32])
    }
    const SALT: [u8; 32] = [9; 32];
    const RULES: [u8; 32] = [3; 32];

    #[test]
    fn commitment_layout_golden_vector() {
        let a = Action::Switch(2);
        let mut bytes = b"monomons:arena:v1".to_vec();
        bytes.extend([1u8; 32]); // program id
        bytes.extend([2u8; 32]); // match
        bytes.extend(RULES);
        bytes.extend([5, 0]); // round 5 LE
        bytes.push(1); // side
        bytes.extend([1, 2]); // borsh(Action::Switch(2)): variant 1, slot 2
        bytes.extend(SALT);
        let want = hashv(&[&bytes]).to_bytes();
        let got = commitment(&key(1), &key(2), &RULES, 5, 1, &a, &SALT);
        assert_eq!(got, want);
        // Pinned for the TS client (A9) to check against.
        assert_eq!(
            got.iter().map(|b| format!("{b:02x}")).collect::<String>(),
            GOLDEN_SWITCH_2
        );
    }
    const GOLDEN_SWITCH_2: &str = "35b931d8b7fa8e7f1abb634c9682ac4d56b85237db975480ceb47e8639e0dddf";

    #[test]
    fn commitment_binds_every_field() {
        let a = Action::Use(Move::Skill);
        let base = commitment(&key(1), &key(2), &RULES, 0, 0, &a, &SALT);
        assert_ne!(base, commitment(&key(1), &key(2), &RULES, 0, 1, &a, &SALT), "side: no mirroring");
        assert_ne!(base, commitment(&key(1), &key(2), &RULES, 1, 0, &a, &SALT), "round");
        assert_ne!(base, commitment(&key(1), &key(4), &RULES, 0, 0, &a, &SALT), "match");
        assert_ne!(base, commitment(&key(7), &key(2), &RULES, 0, 0, &a, &SALT), "program");
        assert_ne!(base, commitment(&key(1), &key(2), &[0; 32], 0, 0, &a, &SALT), "rules");
        assert_ne!(base, commitment(&key(1), &key(2), &RULES, 0, 0, &Action::Use(Move::Burst), &SALT), "action");
        assert_ne!(base, commitment(&key(1), &key(2), &RULES, 0, 0, &a, &[8; 32]), "salt");
    }

    #[test]
    fn coin_depends_on_both_salts_and_the_round() {
        let flips = |f: &dyn Fn(u8) -> bool| (0..=255u8).map(f).filter(|b| *b).count();
        let by0 = flips(&|i| coin(&[[i; 32], [0; 32]], 0));
        let by1 = flips(&|i| coin(&[[0; 32], [i; 32]], 0));
        let byr = flips(&|i| coin(&[[1; 32], [2; 32]], u16::from(i)));
        for n in [by0, by1, byr] {
            assert!((90..=166).contains(&n), "roughly fair: {n}/256");
        }
    }

    #[test]
    fn transcript_chains_and_covers_actions_and_salts() {
        let r = [Some(Action::Use(Move::Basic)), Some(Action::Switch(1))];
        let t1 = fold_transcript(&[0; 32], 0, &r, &[[1; 32], [2; 32]]);
        assert_ne!(t1, fold_transcript(&[0; 32], 0, &[r[1], r[0]], &[[1; 32], [2; 32]]));
        assert_ne!(t1, fold_transcript(&[0; 32], 0, &r, &[[2; 32], [1; 32]]));
        assert_ne!(t1, fold_transcript(&[1; 32], 0, &r, &[[1; 32], [2; 32]]));
        assert_ne!(fold_transcript(&t1, 1, &r, &[[1; 32], [2; 32]]), t1);
        assert_eq!(rules_hash(), rules_hash());
    }

    /// 5★ 101, 102; 4★ 201, 202; 3★ 301, 302.
    fn bring() -> Vec<(u16, Rarity)> {
        vec![(101, Five), (102, Five), (201, Four), (202, Four), (301, Three), (302, Three)]
    }
    fn pick(picks: [u8; 3], reserve: Option<u8>) -> Pick {
        Pick { ban: 0, picks, reserve }
    }

    #[test]
    fn pick_cost_cap_and_reserve_rules() {
        let b = bring();
        assert!(pick_valid(&b, &pick([0, 2, 3], Some(4))), "3+2+2 = 7");
        assert!(pick_valid(&b, &pick([0, 1, 4], Some(5))), "3+3+1 = 7, two 5★ max");
        assert!(!pick_valid(&b, &pick([0, 1, 2], Some(4))), "3+3+2 = 8 over the cap");
        assert!(!pick_valid(&b, &pick([0, 2, 4], Some(3))), "4★ reserve above a 3★ pick");
        assert!(pick_valid(&b, &pick([0, 2, 3], Some(2 + 3))), "3★ reserve");
        assert!(!pick_valid(&b, &pick([0, 2, 6], Some(4))), "index out of the bring");
        assert!(!pick_valid(&b, &pick([0, 2, 2], Some(4))), "same slot twice");
        assert!(!pick_valid(&b, &pick([0, 2, 3], Some(3))), "reserve is a pick");
        assert!(!pick_valid(&b, &pick([0, 2, 3], None)), "a 4+ bring needs a reserve");
        let dup = vec![(301, Three), (301, Three), (302, Three), (201, Four)];
        assert!(!pick_valid(&dup, &pick([0, 1, 2], Some(3))), "two copies of one hero");
        let three = &b[2..5];
        assert!(pick_valid(three, &pick([2, 0, 1], None)), "a 3-bring has no reserve");
        assert!(!pick_valid(three, &pick([2, 0, 1], Some(0))));
    }

    #[test]
    fn a_ban_swaps_in_the_reserve() {
        let ids: Vec<u16> = bring().iter().map(|h| h.0).collect();
        let p = pick([0, 2, 3], Some(4));
        assert_eq!(apply_ban(&ids, &p, 201), [0, 4, 3], "the reserve takes the banned slot");
        assert_eq!(apply_ban(&ids, &p, 999), [0, 2, 3], "banning a hero they didn't pick does nothing");
        assert_eq!(apply_ban(&ids, &p, 301), [0, 2, 3], "banning the reserve does nothing");
        assert_eq!(apply_ban(&ids[..3], &pick([0, 1, 2], None), 101), [0, 1, 2], "no reserve, no ban");
    }
}
