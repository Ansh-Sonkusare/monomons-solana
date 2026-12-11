//! The SlotHashes randomness source: `set_randomness_source`, pull, reveal, `forfeit_pull`, `reroll_pull` and PvE rounds.
mod common;

use anchor_lang::{prelude::Pubkey, AccountDeserialize, Discriminator, Space};
use common::*;
use monomons_v4::{errors::MonomonsError as E, gacha::draw_many, randomness::SLOT_HASHES, state::*, types::*};
use solana_account::Account;
use solana_keypair::Keypair;
use solana_signer::Signer;

const HASH: [u8; 32] = [42; 32];

fn slot_hashes_world() -> World {
    let mut w = World::with_banner();
    let admin = w.admin.insecure_clone();
    w.set_randomness_source(&admin, RandomnessSource::SlotHashes).unwrap();
    w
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
    w.pull_account(ticket).target_slot.unwrap()
}

#[test]
fn set_randomness_source_is_admin_only_and_defaults_to_switchboard() {
    let mut w = World::with_banner();
    assert_eq!(w.config().randomness_source, RandomnessSource::Switchboard);
    let stranger = w.wallet();
    assert_error(w.set_randomness_source(&stranger, RandomnessSource::SlotHashes), E::NotAdmin);
    assert_eq!(w.config().randomness_source, RandomnessSource::Switchboard);
}

#[test]
fn set_randomness_source_grows_a_config_written_without_it() {
    let mut w = World::with_banner();
    let key = config_pda();
    let mut acc = w.svm.get_account(&key).unwrap();
    let before = w.config();
    acc.data.truncate(acc.data.len() - 1);
    acc.lamports = w.svm.minimum_balance_for_rent_exemption(acc.data.len());
    w.svm.set_account(key, Account { ..acc }).unwrap();

    let admin = w.admin.insecure_clone();
    w.set_randomness_source(&admin, RandomnessSource::SlotHashes).unwrap();

    let acc = w.svm.get_account(&key).unwrap();
    assert_eq!(acc.data.len(), 8 + Config::INIT_SPACE);
    assert_eq!(acc.lamports, w.svm.minimum_balance_for_rent_exemption(acc.data.len()));
    assert_eq!(&acc.data[..8], Config::DISCRIMINATOR);
    let after = Config::try_deserialize(&mut acc.data.as_slice()).unwrap();
    assert_eq!(after.randomness_source, RandomnessSource::SlotHashes);
    assert_eq!((after.admin, after.treasury, after.loaners, after.bump), (before.admin, before.treasury, before.loaners, before.bump));
}

#[test]
fn pull_targets_two_slots_ahead_without_a_switchboard_account() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let slot = w.slot();
    let ticket = pull(&mut w, &p, 10);
    let pulled = w.pull_account(&ticket);
    assert_eq!(pulled.target_slot, Some(slot + 2));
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
    w.warp(2);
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
    w.warp(3);
    w.set_slot_hashes(&[(target + 1, [1; 32]), (target, HASH), (target - 1, [2; 32])]);

    let pull_key = pull_pda(&ticket);
    let value = expected_value(HASH, &pull_key);
    let mut banner = w.banner(1);
    let mut pity = w.pity(1, &p.pubkey()).track;
    let slots = banner.slots().to_vec();
    let featured = banner.featured;
    let awards = draw_many(banner.slots_mut(), featured, &mut pity, &value, 10);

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
        w.warp(5);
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

    w.warp(3);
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
    w.warp(3);
    w.set_slot_hashes(&[(target + 1, [1; 32]), (target - 1, [2; 32])]);
    assert_error(w.reveal(&p, &p.pubkey(), 1, &ticket), E::TargetSkipped);
    assert_error(w.forfeit_pull(&p, &p.pubkey(), 1, &ticket), E::NotExpired);

    let (mono, supply, banner, pity) = (w.mono(&p.pubkey()), w.mono_supply(), w.banner(1), w.pity(1, &p.pubkey()));
    w.reroll_pull(&anyone, &ticket).unwrap();
    let new_target = target_slot(&w, &ticket);
    assert_eq!(new_target, w.slot() + 2);
    assert_eq!(w.banner(1).slots(), banner.slots());
    assert_eq!(w.banner(1).pending, banner.pending);
    assert_eq!(w.pity(1, &p.pubkey()).in_flight, pity.in_flight);
    assert_eq!((w.mono(&p.pubkey()), w.mono_supply()), (mono, supply));
    assert!(!w.pull_account(&ticket).revealed);

    assert_error(w.reveal(&anyone, &p.pubkey(), 1, &ticket), E::RandomnessNotReady);
    assert_error(w.reroll_pull(&anyone, &ticket), E::NotSkipped);
    w.warp(3);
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
        w.warp(3);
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
    w.warp(3);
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

    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 1).unwrap();
    w.warp(600);
    assert_error(w.reroll_pull(&p, &rnd), E::WrongRandomness);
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
fn forfeit_is_refused_for_revealed_wrong_player_and_switchboard_pulls() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let other = w.player(1);
    let ticket = pull(&mut w, &p, 1);
    let target = target_slot(&w, &ticket);
    w.warp(3);
    w.set_slot_hashes(&[(target, HASH)]);
    w.reveal(&p, &p.pubkey(), 1, &ticket).unwrap();
    w.warp(600);
    w.set_slot_hashes(&[(w.slot() - 1, [9; 32])]);
    assert_error(w.forfeit_pull(&p, &p.pubkey(), 1, &ticket), E::AlreadyRevealed);

    let second = pull(&mut w, &p, 1);
    w.warp(600);
    w.set_slot_hashes(&[(w.slot() - 1, [9; 32])]);
    assert_error(w.forfeit_pull(&p, &other.pubkey(), 1, &second), E::WrongPuller);

    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 1).unwrap();
    w.warp(600);
    assert_error(w.forfeit_pull(&p, &p.pubkey(), 1, &rnd), E::WrongRandomness);
}

#[test]
fn a_switchboard_pull_ignores_a_passed_sysvar_and_a_slot_hashes_pull_needs_it() {
    let mut w = slot_hashes_world();
    let p = w.player(0);
    let ticket = pull(&mut w, &p, 1);
    let target = target_slot(&w, &ticket);
    w.warp(3);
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
        slot_hashes: None,
    };
    let chars = [character_pda(&pull_pda(&ticket), 0)];
    assert_error(w.send_remaining(&p, &[], accounts, &chars, monomons_v4::instruction::Reveal {}), E::WrongRandomness);
}

// ---------- PvE ----------

fn pve_world() -> (World, Keypair, Pubkey) {
    let mut w = World::with_banner();
    w.create_enemy(1, 901, 5_000, UNIT, 10 * UNIT, Rarity::Five).unwrap();
    let p = w.player(0);
    let c = w.grant_character(&p.pubkey(), 103);
    let admin = w.admin.insecure_clone();
    w.set_randomness_source(&admin, RandomnessSource::SlotHashes).unwrap();
    w.start_pve(&p, &c, 1, 5 * UNIT).unwrap();
    (w, p, c)
}

#[test]
fn pve_commit_needs_the_slot_hashes_sysvar() {
    let (mut w, p, c) = pve_world();
    let rnd = w.new_randomness();
    assert_error(w.commit_pve_turn(&p, &c, Move::Basic, &rnd), E::WrongRandomness);
}

#[test]
fn a_pve_round_resolves_from_the_target_slot_hash() {
    let (mut w, p, c) = pve_world();
    let battle_key = battle_pda(&c);
    let slot = w.slot();
    w.commit_pve_turn(&p, &c, Move::Basic, &SLOT_HASHES).unwrap();
    let committed = w.battle(&battle_key);
    assert_eq!(committed.status, Status::AwaitingRandomness);
    assert_eq!(committed.pending_target_slot, Some(slot + 2));
    assert_eq!(committed.pending_randomness, SLOT_HASHES);

    let anyone = w.wallet();
    w.warp(2);
    w.set_slot_hashes(&[(slot + 2, HASH)]);
    assert_error(w.resolve_pve_turn(&anyone, &c, &SLOT_HASHES), E::RandomnessNotReady);

    w.warp(1);
    w.set_slot_hashes(&[(slot + 3, [1; 32]), (slot + 2, HASH)]);
    w.resolve_pve_turn(&anyone, &c, &SLOT_HASHES).unwrap();
    let b = w.battle(&battle_key);
    assert_eq!(b.status, Status::Active);
    assert_eq!(b.pending_target_slot, None);
    assert!(b.duel.sides[1].hp < 100, "the player's basic landed (the enemy's reply depends on the battle key)");
    assert!(b.duel.turns >= 2, "the enemy answered");
}

#[test]
fn an_expired_pve_commit_ends_by_timeout() {
    let (mut w, p, c) = pve_world();
    let slot = w.slot();
    w.commit_pve_turn(&p, &c, Move::Basic, &SLOT_HASHES).unwrap();
    w.warp(600);
    w.set_slot_hashes(&[(w.slot() - 1, HASH)]);
    let anyone = w.wallet();
    assert!(slot + 2 + 512 < w.slot());
    assert_error(w.resolve_pve_turn(&anyone, &c, &SLOT_HASHES), E::RandomnessExpired);
    w.claim_timeout(&anyone, &c).unwrap();
    assert!(!w.exists(&battle_pda(&c)));
    assert!(!w.character(&c).in_battle);
}
