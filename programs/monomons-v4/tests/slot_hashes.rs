//! The SlotHashes randomness source: pull, reveal, `forfeit_pull`, `reroll_pull` and PvE rounds.
mod common;

use anchor_lang::prelude::Pubkey;
use common::*;
use monomons_v4::{errors::MonomonsError as E, gacha::draw_many, randomness::{SLOT_HASHES, TARGET_DELAY as D}, state::*, types::*};
use solana_account::Account;
use solana_keypair::Keypair;
use solana_signer::Signer;

const HASH: [u8; 32] = [42; 32];

fn slot_hashes_world() -> World {
    World::with_banner()
}

fn expected_value(hash: [u8; 32], key: &Pubkey) -> [u8; 32] {
    solana_sha256_hasher::hashv(&[&hash, key.as_ref()]).to_bytes()
}

fn pull(w: &mut World, player: &Keypair, count: u8) -> Pubkey {
    let ticket = Pubkey::new_unique();
    w.pull(player, 1, &ticket, count).unwrap();
    ticket
}

fn target_slot(w: &World, ticket: &Pubkey) -> u64 {
    w.pull_account(ticket).target_slot
}

/// opus L4: a target 2 slots out sits inside the committing leader's own 4-slot window, so one
/// leader could both land the commit and grind or skip the target. The target is a later leader's.
#[test]
fn the_target_slot_belongs_to_a_later_leader_window() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    for _ in 0..4 {
        let ticket = pull(&mut w, &p, 1);
        let (slot, target) = (w.slot(), w.pull_account(&ticket).target_slot);
        assert!(target >= slot + 8 && target / 4 > slot / 4 + 1, "commit at {slot} targets {target}");
        w.reveal_randomness(&ticket, HASH);
        w.reveal(&p, &p.pubkey(), 1, &ticket).unwrap();
        w.warp(1);
    }
}

#[test]
fn pull_reserves_supply_and_burns_the_mono() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let ticket = pull(&mut w, &p, 10);
    let pulled = w.pull_account(&ticket);
    assert_eq!((pulled.randomness, pulled.count), (ticket, 10));
    assert_eq!(w.mono(&p.pubkey()), GRANT - 10 * PULL_PRICE);
    assert_eq!(w.banner(1).pending, 10);
}

#[test]
fn reveal_is_refused_until_the_target_slot_has_passed() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let ticket = pull(&mut w, &p, 1);
    let target = target_slot(&w, &ticket);
    w.set_slot_hashes(&[(target, HASH)]);
    w.warp(D);
    assert_eq!(w.slot(), target);
    assert_error(w.reveal(&p, &p.pubkey(), 1, &ticket), E::RandomnessNotReady);
    assert_eq!(w.banner(1).pending, 1);
}

#[test]
fn a_ten_pull_reveals_from_sha256_of_the_target_hash_and_the_pull() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let revealer = w.wallet();
    let ticket = pull(&mut w, &p, 10);
    let target = target_slot(&w, &ticket);
    w.warp(D + 1);
    w.set_slot_hashes(&[(target + 1, [1; 32]), (target, HASH), (target - 1, [2; 32])]);

    let pull_key = pull_pda(&ticket);
    let value = expected_value(HASH, &pull_key);
    let mut banner = w.banner(1);
    let mut pity = w.pity(1, &p.pubkey()).track;
    let slots = banner.slots().to_vec();
    let featured = banner.featured;
    let odds = banner.odds;
    let awards = draw_many(banner.slots_mut(), featured, &odds, &mut pity, &value, 10);

    w.reveal(&revealer, &p.pubkey(), 1, &ticket).unwrap();
    for (i, a) in awards.iter().enumerate() {
        let c = w.character(&character_pda(&pull_key, i as u8));
        assert_eq!((c.owner, c.hero_id, c.serial), (p.pubkey(), slots[a.slot].hero_id, a.serial));
    }
    assert_eq!(w.banner(1).slots(), banner.slots());
    assert_eq!(w.banner(1).pending, 0);
    let after = w.pity(1, &p.pubkey());
    assert_eq!((after.track, after.in_flight), (pity, None));
    assert_error(w.reveal(&revealer, &p.pubkey(), 1, &ticket), E::AlreadyRevealed);
}

#[test]
fn the_same_slot_hash_always_gives_the_same_heroes() {
    let ticket = Pubkey::new_unique();
    let reveal = |hash: [u8; 32]| {
        let mut w = slot_hashes_world();
        let p = w.player(0);
        w.pull(&p, 1, &ticket, 10).unwrap();
        let target = target_slot(&w, &ticket);
        w.warp(D + 3);
        w.set_slot_hashes(&[(target, hash)]);
        w.reveal(&p, &p.pubkey(), 1, &ticket).unwrap();
        (0..10).map(|i| w.character(&character_pda(&pull_pda(&ticket), i)).hero_id).collect::<Vec<_>>()
    };
    assert_eq!(reveal(HASH), reveal(HASH));
    let others: Vec<_> = (0..8u8).map(|i| reveal([i; 32])).collect();
    assert!(others.iter().any(|c| *c != others[0]), "different slot hashes should roll differently");
}

#[test]
fn an_expired_pull_is_forfeited_releasing_supply_and_pity_but_not_mono() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let anyone = w.wallet();
    let ticket = pull(&mut w, &p, 10);
    let target = target_slot(&w, &ticket);
    let pull_key = pull_pda(&ticket);

    w.warp(D + 1);
    w.set_slot_hashes(&[(target, HASH)]);
    assert_error(w.forfeit_pull(&anyone, &p.pubkey(), 1, &ticket), E::NotExpired);

    w.warp(600);
    w.set_slot_hashes(&[(w.slot() - 1, [9; 32])]);
    assert_error(w.reveal(&anyone, &p.pubkey(), 1, &ticket), E::RandomnessExpired);

    let (mono, supply, banner) = (w.mono(&p.pubkey()), w.mono_supply(), w.banner(1));
    let (rent, sol) = (w.svm.get_account(&pull_key).unwrap().lamports, w.svm.get_balance(&p.pubkey()).unwrap());
    assert_eq!(banner.pending, 10);
    assert_eq!(w.pity(1, &p.pubkey()).in_flight, Some(pull_key));
    w.forfeit_pull(&anyone, &p.pubkey(), 1, &ticket).unwrap();

    let after = w.banner(1);
    assert_eq!(after.pending, 0);
    assert_eq!(after.slots(), banner.slots(), "no slot's minted count moves");
    assert_eq!((w.mono(&p.pubkey()), w.mono_supply()), (mono, supply), "the MONO stays burned");
    assert_eq!(w.pity(1, &p.pubkey()).in_flight, None);
    assert!(w.svm.get_account(&pull_key).is_none());
    assert!(w.svm.get_account(&character_pda(&pull_key, 0)).is_none());
    assert_eq!(w.svm.get_balance(&p.pubkey()).unwrap(), sol + rent);
}

#[test]
fn a_skipped_target_is_rerolled_not_forfeited_and_a_later_reveal_mints() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let anyone = w.wallet();
    let ticket = pull(&mut w, &p, 1);
    let target = target_slot(&w, &ticket);
    w.warp(D + 1);
    w.set_slot_hashes(&[(target + 1, [1; 32]), (target - 1, [2; 32])]);
    assert_error(w.reveal(&p, &p.pubkey(), 1, &ticket), E::TargetSkipped);
    assert_error(w.forfeit_pull(&p, &p.pubkey(), 1, &ticket), E::NotExpired);

    let (mono, supply, banner, pity) = (w.mono(&p.pubkey()), w.mono_supply(), w.banner(1), w.pity(1, &p.pubkey()));
    w.reroll_pull(&anyone, &ticket).unwrap();
    let new_target = target_slot(&w, &ticket);
    assert_eq!(new_target, w.slot() + D);
    assert_eq!(w.banner(1).slots(), banner.slots());
    assert_eq!(w.banner(1).pending, banner.pending);
    assert_eq!(w.pity(1, &p.pubkey()).in_flight, pity.in_flight);
    assert_eq!((w.mono(&p.pubkey()), w.mono_supply()), (mono, supply));
    assert!(!w.pull_account(&ticket).revealed);

    assert_error(w.reveal(&anyone, &p.pubkey(), 1, &ticket), E::RandomnessNotReady);
    assert_error(w.reroll_pull(&anyone, &ticket), E::NotSkipped);
    w.warp(D + 1);
    w.set_slot_hashes(&[(new_target, HASH)]);
    w.reveal(&anyone, &p.pubkey(), 1, &ticket).unwrap();
    assert_eq!((w.banner(1).pending, w.banner(1).minted()), (0, banner.minted() + 1));
    assert_eq!(w.character(&character_pda(&pull_pda(&ticket), 0)).owner, p.pubkey());
}

#[test]
fn a_rerolled_target_that_is_skipped_again_can_be_rerolled_again() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let ticket = pull(&mut w, &p, 1);
    for _ in 0..2 {
        let target = target_slot(&w, &ticket);
        w.warp(D + 1);
        w.set_slot_hashes(&[(target + 1, [1; 32]), (target - 1, [2; 32])]);
        w.reroll_pull(&p, &ticket).unwrap();
        assert!(target_slot(&w, &ticket) > target);
    }
}

#[test]
fn reroll_is_refused_unless_the_target_is_provably_skipped() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let ticket = pull(&mut w, &p, 1);
    let target = target_slot(&w, &ticket);

    assert_error(w.reroll_pull(&p, &ticket), E::NotSkipped);
    w.warp(D + 1);
    w.set_slot_hashes(&[(target + 1, [1; 32]), (target, HASH), (target - 1, [2; 32])]);
    assert_error(w.reroll_pull(&p, &ticket), E::NotSkipped);
    w.set_slot_hashes(&[(target - 1, [2; 32])]);
    assert_error(w.reroll_pull(&p, &ticket), E::NotSkipped);
    w.set_slot_hashes(&[]);
    assert_error(w.reroll_pull(&p, &ticket), E::NotSkipped);
    assert_eq!(target_slot(&w, &ticket), target);

    w.set_slot_hashes(&[(target, HASH)]);
    w.reveal(&p, &p.pubkey(), 1, &ticket).unwrap();
    assert_error(w.reroll_pull(&p, &ticket), E::AlreadyRevealed);
}

#[test]
fn an_aged_out_target_is_forfeited_not_rerolled() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let ticket = pull(&mut w, &p, 1);
    w.warp(600);
    let now = w.slot();
    w.set_slot_hashes(&[(now - 1, [9; 32]), (now - 2, [8; 32])]);
    assert_error(w.reroll_pull(&p, &ticket), E::NotSkipped);
    assert_error(w.reveal(&p, &p.pubkey(), 1, &ticket), E::RandomnessExpired);
    w.forfeit_pull(&p, &p.pubkey(), 1, &ticket).unwrap();
    assert_eq!(w.banner(1).pending, 0);
}

#[test]
fn forfeit_is_refused_for_revealed_and_wrong_player_pulls() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let other = w.player(1);
    let ticket = pull(&mut w, &p, 1);
    let target = target_slot(&w, &ticket);
    w.warp(D + 1);
    w.set_slot_hashes(&[(target, HASH)]);
    w.reveal(&p, &p.pubkey(), 1, &ticket).unwrap();
    w.warp(600);
    w.set_slot_hashes(&[(w.slot() - 1, [9; 32])]);
    assert_error(w.forfeit_pull(&p, &p.pubkey(), 1, &ticket), E::AlreadyRevealed);

    let second = pull(&mut w, &p, 1);
    w.warp(600);
    w.set_slot_hashes(&[(w.slot() - 1, [9; 32])]);
    assert_error(w.forfeit_pull(&p, &other.pubkey(), 1, &second), E::WrongPuller);
}

#[test]
fn reveal_needs_the_slot_hashes_sysvar() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let ticket = pull(&mut w, &p, 1);
    let target = target_slot(&w, &ticket);
    w.warp(D + 1);
    w.set_slot_hashes(&[(target, HASH)]);
    let banner = banner_pda(1);
    let accounts = monomons_v4::accounts::Reveal {
        revealer: p.pubkey(),
        puller: p.pubkey(),
        banner,
        pity: pity_pda(&banner, &p.pubkey()),
        pull: pull_pda(&ticket),
        randomness_account: ticket,
        system_program: anchor_lang::system_program::ID,
        slot_hashes: ticket,
    };
    let chars = [character_pda(&pull_pda(&ticket), 0)];
    assert_error(w.send_remaining(&p, &[], accounts, &chars, monomons_v4::instruction::Reveal {}), E::WrongRandomness);
}

// ---------- PvE ----------

fn pve_world() -> (World, Keypair, Pubkey) {
    let mut w = World::with_banner();
    w.create_enemy(1, 901, 10 * UNIT, Rarity::Five).unwrap();
    let p = w.player(0);
    let c = w.grant_character(&p.pubkey(), 103);
    w.start_pve(&p, &c, 1).unwrap();
    (w, p, c)
}

#[test]
fn a_pve_round_resolves_from_the_target_slot_hash() {
    let (mut w, p, c) = pve_world();
    let battle_key = battle_pda(&c);
    let slot = w.slot();
    w.commit_pve_turn(&p, &c, Move::Basic).unwrap();
    let committed = w.battle(&battle_key);
    assert_eq!(committed.status, Status::AwaitingRandomness);
    assert_eq!(committed.pending_target_slot, slot + D);

    let anyone = w.wallet();
    w.warp(D);
    w.set_slot_hashes(&[(slot + D, HASH)]);
    assert_error(w.resolve_pve_turn(&anyone, &c, &SLOT_HASHES), E::RandomnessNotReady);

    w.warp(1);
    w.set_slot_hashes(&[(slot + D + 1, [1; 32]), (slot + D, HASH)]);
    w.resolve_pve_turn(&anyone, &c, &SLOT_HASHES).unwrap();
    let b = w.battle(&battle_key);
    assert_eq!(b.status, Status::Active);
    assert_eq!(b.pending_target_slot, 0);
    assert!(b.duel.sides[1].hp < 100, "the player's basic landed (the enemy's reply depends on the battle key)");
    assert!(b.duel.turns >= 2, "the enemy answered");
}

#[test]
fn an_expired_pve_commit_ends_by_timeout() {
    let (mut w, p, c) = pve_world();
    let slot = w.slot();
    w.commit_pve_turn(&p, &c, Move::Basic).unwrap();
    w.warp(600);
    w.set_slot_hashes(&[(w.slot() - 1, HASH)]);
    let anyone = w.wallet();
    assert!(slot + D + 512 < w.slot());
    assert_error(w.resolve_pve_turn(&anyone, &c, &SLOT_HASHES), E::TurnExpired);
    w.claim_timeout(&anyone, &c).unwrap();
    assert!(!w.exists(&battle_pda(&c)));
    assert!(!w.character(&c).in_battle);
}

// ---------- review fixes ----------

/// codex H1: a Switchboard request seeded last slot and already revealed passed `pull`'s freshness
/// check, so its known value decided the pull in the same slot. v4 reads SlotHashes only, so an
/// account's contents never decide a pull and the reveal waits for a future slot.
#[test]
fn an_already_revealed_switchboard_account_cannot_decide_a_pull() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let known = Pubkey::new_unique();
    let slot = w.slot();
    let mut data = vec![0u8; 8 + 32 * 3 + 8 + 32 + 8 + 32 + 96 + 128];
    data[..8].copy_from_slice(&[10, 66, 229, 135, 220, 239, 217, 114]);
    data[104..112].copy_from_slice(&(slot - 1).to_le_bytes());
    data[144..152].copy_from_slice(&slot.to_le_bytes());
    data[152..184].copy_from_slice(&[7; 32]);
    let owner = Pubkey::from_str_const("Aio4gaXjXzJNVLtzwtNVmSqGKpANtXhybbkhtAC94ji2");
    w.svm.set_account(known, Account { lamports: 10_000_000, data, owner, executable: false, rent_epoch: 0 }).unwrap();
    w.pull(&p, 1, &known, 1).unwrap();
    assert!(w.reveal(&p, &p.pubkey(), 1, &known).is_err(), "a pull was revealed in its own slot from a value known before it was sent");
    assert!(!w.exists(&character_pda(&pull_pda(&known), 0)));
}

/// opus H1: in the first block after a skipped target, the sysvar's newest entry is still older than
/// the target, so the lookup said "missing" and `forfeit_pull` burned an honest pull. That state is
/// "not yet": forfeit refuses it, reveal says not ready, reroll says not skipped.
#[test]
fn opus_forfeit_must_not_fire_in_the_block_right_after_a_skipped_target() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let griefer = w.wallet();
    let ticket = pull(&mut w, &p, 10);
    let target = target_slot(&w, &ticket);
    w.warp(target + 1 - w.slot()); // target was skipped, so the parent (newest entry) is target - 1
    w.set_slot_hashes(&[(target - 1, [2; 32]), (target - 2, [3; 32])]);
    let res = w.forfeit_pull(&griefer, &p.pubkey(), 1, &ticket);
    assert!(res.is_err(), "griefer forfeited a 10-pull {} slot(s) after its target: MONO burned, nothing minted", w.slot() - target);
    assert_error(w.reveal(&p, &p.pubkey(), 1, &ticket), E::RandomnessNotReady);
    assert_error(w.reroll_pull(&p, &ticket), E::NotSkipped);
}

/// opus H2: a PvE round whose target slot was skipped could never resolve, so the deadline passed and
/// `claim_timeout` took the round. A skipped target now resolves from the next produced slot's hash,
/// exactly as if the target had been produced with that hash.
#[test]
fn opus_a_skipped_pve_target_must_not_lose_the_player_the_round() {
    let (mut w, p, c) = pve_world();
    let battle_key = battle_pda(&c);
    w.commit_pve_turn(&p, &c, Move::Basic).unwrap();
    let target = w.battle(&battle_key).pending_target_slot;
    let anyone = w.wallet();
    w.warp(target + 2 - w.slot());
    let before = w.svm.clone();

    w.set_slot_hashes(&[(target + 1, [9; 32]), (target, HASH), (target - 1, [2; 32])]);
    w.resolve_pve_turn(&anyone, &c, &SLOT_HASHES).unwrap();
    let produced = w.battle(&battle_key);

    w.svm = before;
    w.set_slot_hashes(&[(target + 1, HASH), (target - 1, [2; 32])]);
    let res = w.resolve_pve_turn(&anyone, &c, &SLOT_HASHES);
    assert!(res.is_ok(), "a skipped target left the round unresolvable, so the timeout takes it: {:?}", res.err().map(|e| e.err));
    let skipped = w.battle(&battle_key);
    assert_eq!(skipped.status, Status::Active);
    assert_eq!((skipped.duel.sides[0].hp, skipped.duel.sides[1].hp, skipped.duel.turns), (produced.duel.sides[0].hp, produced.duel.sides[1].hp, produced.duel.turns));
}

/// codex M6: `resolve_pve_turn` ignored the deadline, so after a timeout the player could still
/// resolve a favourable round (or reset the deadline) before anyone claimed it.
#[test]
fn a_pve_round_cannot_resolve_after_its_deadline() {
    let (mut w, p, c) = pve_world();
    let battle_key = battle_pda(&c);
    w.commit_pve_turn(&p, &c, Move::Basic).unwrap();
    let b = w.battle(&battle_key);
    w.warp(b.deadline_slot + 1 - w.slot());
    w.set_slot_hashes(&[(w.slot() - 1, [1; 32]), (b.pending_target_slot, HASH)]);
    let anyone = w.wallet();
    assert_error(w.resolve_pve_turn(&p, &c, &SLOT_HASHES), E::TurnExpired);
    w.claim_timeout(&anyone, &c).unwrap();
    assert!(!w.exists(&battle_key));
}
