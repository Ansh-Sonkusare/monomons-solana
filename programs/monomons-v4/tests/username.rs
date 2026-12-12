#![allow(clippy::result_large_err)]
//! LiteSVM tests for usernames: one unique, case-insensitive name per registered wallet, proven by
//! the wallet's own signature, released only by its owner, and untouched by market sales.
mod common;

use anchor_lang::error::ErrorCode;
use anchor_lang::prelude::Pubkey;
use anchor_lang::system_program;
use common::*;
use litesvm::types::TransactionResult;
use monomons_v4::errors::MonomonsError as E;
use monomons_v4::{accounts, instruction, state::Username};
use solana_keypair::Keypair;
use solana_signer::Signer;

/// A name too long to be a seed gets a placeholder key; the program refuses it before the seed check.
fn username_pda(name: &str) -> Pubkey {
    Pubkey::try_find_program_address(&[b"username", name.to_ascii_lowercase().as_bytes()], &monomons_v4::ID)
        .map_or_else(Pubkey::new_unique, |(k, _)| k)
}
fn name_of_pda(wallet: &Pubkey) -> Pubkey {
    pda(&[b"name_of", wallet.as_ref()])
}

/// `owner` signs and pays; `for_wallet` is whose `name_of` record the transaction names.
fn claim_for(w: &mut World, owner: &Keypair, for_wallet: &Pubkey, name: &str) -> TransactionResult {
    let accounts = accounts::ClaimUsername {
        owner: owner.pubkey(),
        player_record: player_pda(for_wallet),
        username: username_pda(name),
        name_of: name_of_pda(for_wallet),
        system_program: system_program::ID,
    };
    w.send(owner, accounts, instruction::ClaimUsername { name: name.to_string() })
}
fn claim(w: &mut World, owner: &Keypair, name: &str) -> TransactionResult {
    claim_for(w, owner, &owner.pubkey(), name)
}
fn release_for(w: &mut World, owner: &Keypair, for_wallet: &Pubkey, name: &str) -> TransactionResult {
    let accounts = accounts::ReleaseUsername {
        owner: owner.pubkey(),
        name_of: name_of_pda(for_wallet),
        username: username_pda(name),
    };
    w.send(owner, accounts, instruction::ReleaseUsername {})
}
fn release(w: &mut World, owner: &Keypair, name: &str) -> TransactionResult {
    release_for(w, owner, &owner.pubkey(), name)
}
fn assert_anchor_error(res: TransactionResult, err: ErrorCode) {
    let code = err as u32;
    let e = res.expect_err("expected the transaction to fail");
    assert!(format!("{:?}", e.err).contains(&format!("Custom({code})")), "expected {err:?}, got {:?}", e.err);
}

#[test]
fn a_registered_wallet_claims_a_name_resolvable_both_ways() {
    let mut w = World::new();
    let a = w.player(0);
    claim(&mut w, &a, "Ansh_01").unwrap();
    let by_name: Username = w.fetch(&username_pda("ansh_01"));
    let by_wallet: Username = w.fetch(&name_of_pda(&a.pubkey()));
    assert_eq!((by_name.owner, by_name.name.as_str()), (a.pubkey(), "Ansh_01"), "display keeps the typed casing");
    assert_eq!((by_wallet.owner, by_wallet.name.as_str()), (a.pubkey(), "Ansh_01"));
    assert_eq!(by_name.claimed_at, by_wallet.claimed_at);
}

#[test]
fn a_name_is_unique_across_case() {
    let mut w = World::new();
    let (a, b) = (w.player(0), w.player(0));
    claim(&mut w, &a, "Nova").unwrap();
    assert_error(claim(&mut w, &b, "nova"), E::NameTaken);
    assert_error(claim(&mut w, &b, "NOVA"), E::NameTaken);
    assert!(!w.exists(&name_of_pda(&b.pubkey())), "a refused claim leaves the wallet unnamed");
}

#[test]
fn bad_names_are_refused() {
    let mut w = World::new();
    let a = w.player(0);
    for name in ["ab", "abcdefghijklmnopq", "has space", "dash-ed", "émile", "_lead", "trail_", "dot.ted", ""] {
        assert_error(claim(&mut w, &a, name), E::BadName);
    }
    let long = "a".repeat(40);
    assert_error(claim(&mut w, &a, &long), E::BadName);
    claim(&mut w, &a, "abc").unwrap();
    release(&mut w, &a, "abc").unwrap();
    claim(&mut w, &a, "a_b_c_d_e_f_g_hi").unwrap();
}

#[test]
fn reserved_names_are_refused_in_any_case() {
    let mut w = World::new();
    let a = w.player(0);
    for name in ["admin", "Admin", "MONOMONS", "mod", "Support", "system"] {
        assert_error(claim(&mut w, &a, name), E::NameReserved);
    }
    claim(&mut w, &a, "admin_fan").unwrap();
}

#[test]
fn one_name_per_wallet() {
    let mut w = World::new();
    let a = w.player(0);
    claim(&mut w, &a, "first").unwrap();
    assert_error(claim(&mut w, &a, "second"), E::AlreadyNamed);
    assert_error(claim(&mut w, &a, "First"), E::AlreadyNamed);
    assert!(!w.exists(&username_pda("second")));
}

#[test]
fn an_unregistered_wallet_cannot_claim() {
    let mut w = World::new();
    let stranger = w.wallet();
    assert_anchor_error(claim(&mut w, &stranger, "ghost"), ErrorCode::AccountNotInitialized);
}

#[test]
fn release_refunds_rent_and_another_wallet_can_take_the_name() {
    let mut w = World::new();
    let (a, b) = (w.player(0), w.player(0));
    claim(&mut w, &a, "Kestrel").unwrap();
    let rent = w.svm.get_account(&username_pda("kestrel")).unwrap().lamports
        + w.svm.get_account(&name_of_pda(&a.pubkey())).unwrap().lamports;
    let before = w.svm.get_balance(&a.pubkey()).unwrap();
    release(&mut w, &a, "Kestrel").unwrap();
    assert_eq!(w.svm.get_balance(&a.pubkey()).unwrap(), before + rent - 5_000, "both records' rent returns, less the fee");
    assert!(!w.exists(&username_pda("kestrel")) && !w.exists(&name_of_pda(&a.pubkey())));
    claim(&mut w, &b, "kestrel").unwrap();
    let taken: Username = w.fetch(&username_pda("kestrel"));
    assert_eq!((taken.owner, taken.name.as_str()), (b.pubkey(), "kestrel"));
    claim(&mut w, &a, "Kestrel2").unwrap();
}

#[test]
fn another_wallet_can_neither_claim_for_nor_release_someone_else() {
    let mut w = World::new();
    let (a, b) = (w.player(0), w.player(0));
    assert_anchor_error(claim_for(&mut w, &b, &a.pubkey(), "puppet"), ErrorCode::ConstraintSeeds);
    claim(&mut w, &a, "Owner").unwrap();
    assert_anchor_error(release_for(&mut w, &b, &a.pubkey(), "Owner"), ErrorCode::ConstraintSeeds);
    claim(&mut w, &b, "Bystander").unwrap();
    assert_anchor_error(release(&mut w, &b, "Owner"), ErrorCode::ConstraintSeeds);
    let still: Username = w.fetch(&username_pda("owner"));
    assert_eq!(still.owner, a.pubkey());
}

#[test]
fn a_name_stays_with_the_seller_when_a_hero_sells() {
    let mut w = World::with_banner();
    let (seller, buyer) = (w.player(0), w.player(0));
    claim(&mut w, &seller, "Merchant").unwrap();
    let c = w.grant_character(&seller.pubkey(), 301);
    w.list(&seller, &c, 10 * UNIT).unwrap();
    w.buy(&buyer, &c, &seller.pubkey(), 10 * UNIT).unwrap();
    assert_eq!(w.character(&c).owner, buyer.pubkey());
    let name: Username = w.fetch(&name_of_pda(&seller.pubkey()));
    assert_eq!(name.owner, seller.pubkey());
    assert!(!w.exists(&name_of_pda(&buyer.pubkey())), "the buyer gets the hero, not the name");
}
