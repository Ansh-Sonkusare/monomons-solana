#![allow(clippy::result_large_err)]
//! LiteSVM tests for direct 3v3 matches (docs/DESIGN-v4-arena.md phase A3).
mod common;

use anchor_lang::{prelude::Pubkey, AnchorSerialize};
use common::*;
use litesvm::types::TransactionResult;
use monomons_v4::{
    accounts, arena,
    constellation::{effective_kit, effective_stats},
    errors::MonomonsError as E,
    commit::{coin, commitment, fold_transcript},
    instruction,
    state::{Match, Phase},
    types::*,
};
use solana_keypair::Keypair;
use solana_signer::Signer;

const NONCE: u64 = 7;
const STAKE: u64 = 10 * UNIT;
const BASIC: Action = Action::Use(Move::Basic);

fn match_pda(creator: &Pubkey, nonce: u64) -> Pubkey {
    pda(&[b"match", creator.as_ref(), &nonce.to_le_bytes()])
}

/// What a verifier decodes from the reveal and replacement transactions.
#[derive(Debug, Clone, Copy)]
enum Round {
    Both { round: u16, actions: [Action; 2], salts: [[u8; 32]; 2] },
    One { round: u16, side: usize, slot: u8 },
}

struct Arena {
    w: World,
    p: [Keypair; 2],
    session: Keypair,
    chars: [Vec<Pubkey>; 2],
    key: Pubkey,
    log: Vec<Round>,
    /// The match's field after each logged round.
    fields: Vec<Field>,
    /// The most compute a resolving reveal used.
    max_cu: u64,
    stake: u64,
}

/// A brings 101 (5★), 201 (4★), 301, 302 (3★). B brings 102, 103 (5★), 301, 302 (3★).
fn arena() -> Arena {
    arena_with([[101, 201, 301, 302], [102, 103, 301, 302]])
}

fn arena_with(ids: [[u16; 4]; 2]) -> Arena {
    let mut w = World::with_banner();
    let p = [w.player(0), w.player(0)];
    let session = w.wallet();
    let chars = ids
        .iter()
        .zip(&p)
        .map(|(ids, k)| ids.iter().map(|&id| w.grant_character(&k.pubkey(), id)).collect())
        .collect::<Vec<Vec<Pubkey>>>();
    let key = match_pda(&p[0].pubkey(), NONCE);
    Arena { w, p, session, chars: [chars[0].clone(), chars[1].clone()], key, log: vec![], fields: vec![], max_cu: 0, stake: STAKE }
}

fn salt(round: u16, side: usize) -> [u8; 32] {
    let mut s = [side as u8 + 1; 32];
    s[..2].copy_from_slice(&round.to_le_bytes());
    s
}

impl Arena {
    fn m(&self) -> Match {
        self.w.fetch(&self.key)
    }

    fn play(&self, signer: &Keypair) -> accounts::Play {
        accounts::Play { signer: signer.pubkey(), arena_match: self.key }
    }

    fn create(&mut self, session: Pubkey) -> TransactionResult {
        let a = self.p[0].insecure_clone();
        let accounts = create_match_accounts(&a.pubkey(), self.key);
        let data = instruction::CreateMatch { nonce: NONCE, opponent: self.p[1].pubkey(), session, stake: self.stake };
        let chars = self.chars[0].clone();
        self.w.send_remaining(&a, &[], accounts, &chars, data)
    }

    fn join_with(&mut self, joiner: &Keypair, chars: &[Pubkey]) -> TransactionResult {
        let accounts = join_match_accounts(&joiner.pubkey(), self.key);
        self.w.send_remaining(joiner, &[], accounts, chars, instruction::JoinMatch { session: Pubkey::default() })
    }

    fn join(&mut self) -> TransactionResult {
        let (b, chars) = (self.p[1].insecure_clone(), self.chars[1].clone());
        self.join_with(&b, &chars)
    }

    fn hash<T: AnchorSerialize>(&self, side: usize, v: &T, salt: [u8; 32]) -> [u8; 32] {
        let m = self.m();
        commitment(&monomons_v4::ID, &self.key, &m.rules_hash, m.round, side as u8, v, &salt)
    }

    fn commit(&mut self, signer: &Keypair, hash: [u8; 32]) -> TransactionResult {
        let accounts = self.play(signer);
        self.w.send(signer, accounts, instruction::Commit { hash })
    }

    fn heroes(&self) -> Vec<Pubkey> {
        self.chars.iter().flatten().map(|c| self.w.hero_of(c)).collect()
    }

    fn reveal_pick(&mut self, signer: &Keypair, pick: Pick, salt: [u8; 32]) -> TransactionResult {
        let (accounts, heroes) = (self.play(signer), self.heroes());
        self.w.send_remaining(signer, &[], accounts, &heroes, instruction::RevealPick { pick, salt })
    }

    fn reveal_turn(&mut self, signer: &Keypair, action: Action, salt: [u8; 32]) -> TransactionResult {
        let accounts = self.play(signer);
        self.w.send(signer, accounts, instruction::RevealTurn { action, salt })
    }

    fn choose(&mut self, signer: &Keypair, slot_index: u8) -> TransactionResult {
        let accounts = self.play(signer);
        self.w.send(signer, accounts, instruction::ChooseReplacement { slot_index })
    }

    fn claim(&mut self, signer: &Keypair) -> TransactionResult {
        let accounts = self.play(signer);
        self.w.send(signer, accounts, instruction::ClaimMatchTimeout {})
    }

    fn close(&mut self, signer: &Keypair) -> TransactionResult {
        let accounts = close_match_accounts(&self.m(), self.key);
        let chars: Vec<Pubkey> = self.chars.iter().flatten().copied().collect();
        self.w.send_remaining(signer, &[], accounts, &chars, instruction::CloseMatch {})
    }

    /// A: picks 101, 201, 301 with reserve 302, bans nothing B brought. B: picks 102, 103, 301 with
    /// reserve 302 and bans 201, so A plays [101, 302, 301].
    fn picks() -> [Pick; 2] {
        [
            Pick { ban: 999, picks: [0, 1, 2], reserve: Some(3) },
            Pick { ban: 201, picks: [0, 1, 2], reserve: Some(3) },
        ]
    }

    fn started(&mut self) {
        self.started_with(Self::picks());
    }

    fn started_with(&mut self, picks: [Pick; 2]) {
        self.create(Pubkey::default()).unwrap();
        self.join().unwrap();
        let p = [self.p[0].insecure_clone(), self.p[1].insecure_clone()];
        for side in 0..2 {
            let h = self.hash(side, &picks[side], salt(0, side));
            self.commit(&p[side], h).unwrap();
        }
        for side in 0..2 {
            self.reveal_pick(&p[side], picks[side], salt(0, side)).unwrap();
        }
    }

    /// Both commit and reveal; returns the second reveal's result.
    fn turn(&mut self, actions: [Action; 2]) -> TransactionResult {
        let round = self.m().round;
        let p = [self.p[0].insecure_clone(), self.p[1].insecure_clone()];
        for side in 0..2 {
            let h = self.hash(side, &actions[side], salt(round, side));
            self.commit(&p[side], h).unwrap();
        }
        self.reveal_turn(&p[0], actions[0], salt(round, 0)).unwrap();
        let r = self.reveal_turn(&p[1], actions[1], salt(round, 1));
        if let Ok(meta) = &r {
            self.max_cu = self.max_cu.max(meta.compute_units_consumed);
            self.log.push(Round::Both { round, actions, salts: [salt(round, 0), salt(round, 1)] });
            self.fields.push(self.m().field);
        }
        r
    }
}

/// Burst when affordable, else Skill off cooldown, else Basic. While both actives are down: Switch to a backup.
fn policy(m: &Match, side: usize) -> Action {
    let f = &m.field;
    if arena::active(f, side).hp == 0 {
        return Action::Switch((0..3).find(|&i| arena::can_switch(f, side, i)).unwrap());
    }
    let h = arena::active(f, side);
    let snap = m.snaps[side][f.active[side] as usize];
    if h.energy >= snap.kit.burst.cost {
        Action::Use(Move::Burst)
    } else if h.skill_cd == 0 {
        Action::Use(Move::Skill)
    } else {
        BASIC
    }
}

/// R1: the transcript, every field and the result follow from `snaps` and the revealed actions alone.
fn replay(m: &Match, log: &[Round]) -> (Vec<Field>, [u8; 32], Option<Outcome>) {
    let mut fields = vec![];
    let mut f = arena::new_field(&m.snaps);
    let mut t = [0u8; 32];
    let mut last = None;
    for r in log {
        match *r {
            Round::Both { round, actions, salts } => {
                t = fold_transcript(&t, round, &actions.map(Some), &salts);
                if (0..2).all(|i| arena::active(&f, i).hp == 0) {
                    for (i, a) in actions.iter().enumerate() {
                        let Action::Switch(s) = a else { panic!("both-down round") };
                        arena::replace(&mut f, i, *s);
                    }
                } else {
                    last = Some(arena::resolve_turn(&mut f, &m.snaps, actions, coin(&salts, round)));
                }
            }
            Round::One { round, side, slot } => {
                arena::replace(&mut f, side, slot);
                let mut revealed = [None; 2];
                revealed[side] = Some(Action::Switch(slot));
                t = fold_transcript(&t, round, &revealed, &[[0; 32]; 2]);
            }
        }
        fields.push(f);
    }
    (fields, t, last)
}

/// Plays to the end with `policy`, checks the replay against the account, and returns it.
fn play_out(a: &mut Arena) -> (Match, usize) {
    let mut replaced = 0;
    while a.m().phase != Phase::Finished {
        let m = a.m();
        match m.phase {
            Phase::TurnCommit => {
                a.turn([policy(&m, 0), policy(&m, 1)]).unwrap();
            }
            Phase::Replace => {
                let side = (0..2).find(|&i| arena::active(&m.field, i).hp == 0).unwrap();
                let slot = (0..3).find(|&i| arena::can_switch(&m.field, side, i)).unwrap();
                let signer = a.p[side].insecure_clone();
                a.choose(&signer, slot).unwrap();
                a.log.push(Round::One { round: m.round, side, slot });
                a.fields.push(a.m().field);
                replaced += 1;
            }
            p => panic!("unexpected phase {p:?}"),
        }
    }
    let m = a.m();
    let (fields, transcript, last) = replay(&m, &a.log);
    assert_eq!(fields, a.fields);
    assert_eq!(transcript, m.transcript);
    let expected_winner = match last.unwrap() {
        Outcome::Win(w) => Some(w),
        Outcome::Draw => None,
        o => panic!("ended on {o:?}"),
    };
    assert_eq!(m.winner, expected_winner);
    (m, replaced)
}

#[test]
fn full_match_settles_replays_and_closes() {
    let mut a = arena();
    a.started();
    let m = a.m();
    assert_eq!(m.phase, Phase::TurnCommit);
    assert_eq!(m.snaps[0].map(|s| s.hero_id), [101, 302, 301], "B's ban swapped A's reserve in");
    assert_eq!(m.snaps[1].map(|s| s.hero_id), [102, 103, 301]);
    assert_eq!(m.round, 1);
    let (m, replaced) = play_out(&mut a);
    assert!(replaced > 0, "the match exercised a replacement");
    assert!(a.max_cu < 200_000, "a turn fits one transaction with room to spare");

    let stranger = a.w.wallet();
    let creator_lamports = a.w.svm.get_account(&a.p[0].pubkey()).unwrap().lamports;
    let supply = a.w.mono_supply();
    a.close(&stranger).unwrap();
    let w = m.winner.expect("decided") as usize;
    assert_eq!(a.w.mono(&a.p[w].pubkey()), GRANT - STAKE + 18_400_000, "the winner takes both stakes less the 8% rake");
    assert_eq!(a.w.mono(&a.p[1 - w].pubkey()), GRANT - STAKE);
    assert_eq!((a.w.season_mono(), supply - a.w.mono_supply()), (640_000, 960_000), "rake: 40% to the vault, 60% burned");
    assert!(!a.w.exists(&match_escrow_pda(&a.key)));
    assert!(!a.w.exists(&a.key));
    assert!(a.w.svm.get_account(&a.p[0].pubkey()).unwrap().lamports > creator_lamports, "rent back to the creator");
    for c in a.chars.iter().flatten() {
        assert!(!a.w.character(c).in_battle);
    }
}

#[test]
fn a_friendly_at_stake_0_moves_no_mono_and_closes_its_escrow() {
    let mut a = arena();
    a.stake = 0;
    let (supply, vault) = (a.w.mono_supply(), a.w.season_mono());
    a.started();
    let (m, _) = play_out(&mut a);
    assert_eq!(m.stake, 0);
    let mut no_escrow = close_match_accounts(&m, a.key);
    no_escrow.escrow = None;
    let stranger = a.w.wallet();
    let chars: Vec<Pubkey> = a.chars.iter().flatten().copied().collect();
    assert_error(a.w.send_remaining(&stranger, &[], no_escrow, &chars, instruction::CloseMatch {}), E::WrongBattleAccount);
    a.close(&stranger).unwrap();
    for p in &a.p {
        assert_eq!(a.w.mono(&p.pubkey()), GRANT, "a friendly is free win or lose");
    }
    assert_eq!((a.w.mono_supply(), a.w.season_mono()), (supply, vault), "no rake on a friendly");
    assert!(!a.w.exists(&match_escrow_pda(&a.key)) && !a.w.exists(&a.key));
    assert!(a.chars.iter().flatten().all(|c| !a.w.character(c).in_battle));
}

#[test]
fn create_and_join_lock_the_brings_and_cancel_unlocks() {
    let mut a = arena();
    let b = a.p[1].insecure_clone();
    let theirs = a.chars[1].clone();
    // two characters is not a bring
    let short = a.chars[0][..2].to_vec();
    let creator = a.p[0].insecure_clone();
    let accounts = create_match_accounts(&creator.pubkey(), a.key);
    let data = instruction::CreateMatch { nonce: NONCE, opponent: b.pubkey(), session: Pubkey::default(), stake: STAKE };
    assert_error(a.w.send_remaining(&creator, &[], accounts, &short, data), E::BadBring);
    let accounts = create_match_accounts(&creator.pubkey(), a.key);
    let data = instruction::CreateMatch { nonce: NONCE, opponent: b.pubkey(), session: Pubkey::default(), stake: STAKE };
    assert_error(a.w.send_remaining(&creator, &[], accounts, &theirs, data), E::NotOwner);
    let mine = a.chars[0].clone();
    let accounts = create_match_accounts(&creator.pubkey(), a.key);
    let data = instruction::CreateMatch { nonce: NONCE, opponent: b.pubkey(), session: Pubkey::default(), stake: STAKE + 1 };
    assert_error(a.w.send_remaining(&creator, &[], accounts, &mine, data), E::NotATableStake);

    a.create(Pubkey::default()).unwrap();
    assert!(a.chars[0].iter().all(|c| a.w.character(c).in_battle));
    let stranger = a.w.player(0);
    assert_error(a.join_with(&stranger, &theirs), E::NotTarget);
    assert_error(a.join_with(&b, &mine), E::NotOwner);

    let creator = a.p[0].insecure_clone();
    let accounts = cancel_match_accounts(&creator.pubkey(), a.key);
    assert_eq!(a.w.mono(&creator.pubkey()), GRANT - STAKE, "the stake is escrowed");
    a.w.send_remaining(&creator, &[], accounts, &mine, instruction::CancelMatch {}).unwrap();
    assert!(!a.w.exists(&a.key) && !a.w.exists(&match_escrow_pda(&a.key)));
    assert_eq!(a.w.mono(&creator.pubkey()), GRANT, "cancel refunds the stake");
    assert!(a.chars[0].iter().all(|c| !a.w.character(c).in_battle));
}

#[test]
fn a_character_cannot_be_brought_twice() {
    let mut a = arena();
    let c = a.chars[0][0];
    a.chars[0] = vec![c, c, a.chars[0][1]];
    assert_error(a.create(Pubkey::default()), E::AlreadyInBattle);
}

#[test]
fn non_reveal_forfeits_the_match() {
    let mut a = arena();
    a.started();
    let p = [a.p[0].insecure_clone(), a.p[1].insecure_clone()];
    let round = a.m().round;
    for (side, k) in p.iter().enumerate() {
        let h = a.hash(side, &BASIC, salt(round, side));
        a.commit(k, h).unwrap();
    }
    a.reveal_turn(&p[0], BASIC, salt(round, 0)).unwrap();
    let anyone = a.w.wallet();
    assert_error(a.claim(&anyone), E::NotExpired);
    a.w.warp(REVEAL_SLOTS + 1);
    assert_error(a.reveal_turn(&p[1], BASIC, salt(round, 1)), E::PhaseExpired);
    a.claim(&anyone).unwrap();
    let m = a.m();
    assert_eq!((m.phase, m.winner), (Phase::Finished, Some(0)));
}

#[test]
fn mirror_commit_is_rejected() {
    let mut a = arena();
    a.started();
    let p = [a.p[0].insecure_clone(), a.p[1].insecure_clone()];
    let round = a.m().round;
    let h = a.hash(0, &Action::Use(Move::Burst), salt(round, 0));
    a.commit(&p[0], h).unwrap();
    a.commit(&p[1], h).unwrap(); // B copies A's hash
    a.reveal_turn(&p[0], Action::Use(Move::Burst), salt(round, 0)).unwrap();
    // B copies A's reveal: the commitment binds the side, so it can't match.
    assert_error(a.reveal_turn(&p[1], Action::Use(Move::Burst), salt(round, 0)), E::BadReveal);
    assert_eq!(a.m().phase, Phase::TurnReveal);
}

#[test]
fn reveals_wait_for_both_commits_and_need_the_committed_salt() {
    let mut a = arena();
    a.started();
    let p = [a.p[0].insecure_clone(), a.p[1].insecure_clone()];
    let round = a.m().round;
    let h = a.hash(0, &BASIC, salt(round, 0));
    a.commit(&p[0], h).unwrap();
    assert_error(a.commit(&p[0], h), E::AlreadyCommitted);
    assert_error(a.reveal_turn(&p[0], BASIC, salt(round, 0)), E::WrongPhase);
    let h = a.hash(1, &BASIC, salt(round, 1));
    a.commit(&p[1], h).unwrap();
    assert_error(a.reveal_turn(&p[0], BASIC, [0; 32]), E::BadReveal);
    assert_error(a.reveal_turn(&p[0], Action::Use(Move::Guard), salt(round, 0)), E::BadReveal);
    a.reveal_turn(&p[0], BASIC, salt(round, 0)).unwrap();
    assert_error(a.reveal_turn(&p[0], BASIC, salt(round, 0)), E::AlreadyRevealed);
    let stranger = a.w.wallet();
    assert_error(a.reveal_turn(&stranger, BASIC, salt(round, 1)), E::NotInMatch);
}

#[test]
fn a_session_key_plays_for_its_side() {
    let mut a = arena();
    let s = a.session.insecure_clone();
    a.create(s.pubkey()).unwrap();
    a.join().unwrap();
    let picks = Arena::picks();
    let h = a.hash(0, &picks[0], salt(0, 0));
    a.commit(&s, h).unwrap();
    let b = a.p[1].insecure_clone();
    let h = a.hash(1, &picks[1], salt(0, 1));
    a.commit(&b, h).unwrap();
    a.reveal_pick(&s, picks[0], salt(0, 0)).unwrap();
    a.reveal_pick(&b, picks[1], salt(0, 1)).unwrap();
    assert_eq!(a.m().phase, Phase::TurnCommit);
}

#[test]
fn a_session_key_may_not_be_the_other_player() {
    let mut a = arena();
    let b = a.p[1].pubkey();
    a.create(b).unwrap();
    assert_error(a.join(), E::BadSession);
}

#[test]
fn an_invalid_team_forfeits_at_reveal() {
    let mut a = arena();
    a.create(Pubkey::default()).unwrap();
    a.join().unwrap();
    let p = [a.p[0].insecure_clone(), a.p[1].insecure_clone()];
    let good = Arena::picks()[0];
    // The reserve is one of the picks.
    let bad = Pick { ban: 0, picks: [0, 1, 2], reserve: Some(1) };
    let h = a.hash(0, &good, salt(0, 0));
    a.commit(&p[0], h).unwrap();
    let h = a.hash(1, &bad, salt(0, 1));
    a.commit(&p[1], h).unwrap();
    a.reveal_pick(&p[1], bad, salt(0, 1)).unwrap();
    let m = a.m();
    assert_eq!((m.phase, m.winner), (Phase::Finished, Some(0)));
}

#[test]
fn the_chess_clock_spends_the_bank_and_a_missed_commit_forfeits() {
    let mut a = arena();
    a.started();
    let p = [a.p[0].insecure_clone(), a.p[1].insecure_clone()];
    let round = a.m().round;
    a.w.warp(FREE_SLOTS + 100);
    let h = a.hash(0, &BASIC, salt(round, 0));
    a.commit(&p[0], h).unwrap();
    assert_eq!(a.m().bank, [BANK_SLOTS - 100, BANK_SLOTS]);
    let anyone = a.w.wallet();
    assert_error(a.claim(&anyone), E::NotExpired);
    a.w.warp(u64::from(BANK_SLOTS) - 100 + 1);
    let h = a.hash(1, &BASIC, salt(round, 1));
    assert_error(a.commit(&p[1], h), E::PhaseExpired);
    a.claim(&anyone).unwrap();
    assert_eq!(a.m().winner, Some(0));
}

#[test]
fn both_missing_is_a_draw() {
    let mut a = arena();
    a.started();
    a.w.warp(FREE_SLOTS + u64::from(BANK_SLOTS) + 1);
    let anyone = a.w.wallet();
    a.claim(&anyone).unwrap();
    let m = a.m();
    assert_eq!((m.phase, m.winner), (Phase::Finished, None));
    a.close(&anyone).unwrap();
    assert_eq!((a.w.mono(&a.p[0].pubkey()), a.w.mono(&a.p[1].pubkey()), a.w.season_mono()), (GRANT, GRANT, 0), "a draw refunds both stakes, no rake");
}

#[test]
fn a_replacement_must_be_a_live_backup() {
    let mut a = arena();
    a.started();
    // Burst-first until someone's active faints.
    while a.m().phase == Phase::TurnCommit {
        let m = a.m();
        a.turn([policy(&m, 0), policy(&m, 1)]).unwrap();
    }
    let m = a.m();
    assert_eq!(m.phase, Phase::Replace, "{:?}", m.field);
    let side = (0..2).find(|&i| arena::active(&m.field, i).hp == 0).unwrap();
    let (down, up) = (a.p[side].insecure_clone(), a.p[1 - side].insecure_clone());
    let active = m.field.active[side];
    assert_error(a.choose(&down, active), E::BadSwitch);
    assert_error(a.choose(&down, 3), E::BadSwitch);
    assert_error(a.choose(&up, 1), E::WrongPhase);
    let slot = (0..3).find(|&i| arena::can_switch(&m.field, side, i)).unwrap();
    a.choose(&down, slot).unwrap();
    assert_eq!(a.m().phase, Phase::TurnCommit);
    assert_eq!(a.m().field.active[side], slot);
}

#[test]
fn a_mirror_lead_settles_speed_ties_with_the_coin_and_still_replays() {
    // Both lead with Korrath (102, spd 9). Whoever bursts first stuns the other's burst, so the
    // salts' coin decides the turn both reach full energy.
    let mut a = arena_with([[102, 201, 301, 302], [102, 103, 301, 302]]);
    a.started_with([
        Pick { ban: 999, picks: [0, 1, 2], reserve: Some(3) },
        Pick { ban: 999, picks: [0, 1, 2], reserve: Some(3) },
    ]);
    assert_eq!(a.m().snaps.map(|t| t[0].hero_id), [102, 102]);
    let (m, _) = play_out(&mut a);
    assert_eq!(m.phase, Phase::Finished);
}

// ---------- constellations and loaners ----------

#[test]
fn a_c6_hero_is_snapshotted_at_its_effective_stats_and_kit() {
    let mut a = arena();
    let c = a.chars[0][0];
    a.w.edit_character(&c, |c| c.constellation = 6);
    a.started();
    let m = a.m();
    let (h101, h102) = (a.w.hero(101), a.w.hero(102));
    let c6 = m.snaps[0][0];
    assert_eq!(c6.hero_id, 101);
    assert_eq!(c6.stats, effective_stats(&h101.stats, &h101.constellations, 6));
    assert_eq!(c6.kit, effective_kit(&h101.kit, &h101.constellations, 6));
    assert_ne!(c6.stats, h101.stats, "C6 differs from the base");
    assert_eq!((m.snaps[1][0].stats, m.snaps[1][0].kit), (h102.stats, h102.kit), "the C0 side stays at base");
    assert_eq!(m.field.team[0][0].hp, c6.stats.hp, "the fight starts at the C6 HP");
    play_out(&mut a);
}

#[test]
fn a_player_can_bring_their_three_loaners_but_still_cannot_wager_them() {
    let mut a = arena_with([[101, 201, 301, 302], [102, 103, 301, 302]]);
    a.w.set_loaners([301, 302, 901]).unwrap();
    let me = a.w.player(0);
    a.key = match_pda(&me.pubkey(), NONCE);
    a.chars[0] = (0..3).map(|i| loaner_pda(&me.pubkey(), i)).collect();
    a.p[0] = me.insecure_clone();
    let no_ban = Pick { ban: 999, picks: [0, 1, 2], reserve: None };
    a.started_with([no_ban, Pick { reserve: Some(3), ..no_ban }]);
    assert_eq!(a.m().snaps[0].map(|s| s.hero_id), [301, 302, 901]);
    play_out(&mut a);
    let stranger = a.w.wallet();
    a.close(&stranger).unwrap();

    let l0 = a.chars[0][0];
    assert!(a.w.character(&l0).loaner && !a.w.character(&l0).in_battle);
    assert_error(a.w.create_challenge(&me, &l0, STAKE, None), E::LoanerLocked);
    let foe = a.w.player(0);
    let theirs = a.w.grant_character(&foe.pubkey(), 301);
    a.w.create_challenge(&foe, &theirs, STAKE, None).unwrap();
    assert_error(a.w.accept_challenge(&me, &theirs, &l0), E::LoanerLocked);
}
