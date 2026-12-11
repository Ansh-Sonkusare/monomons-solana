mod common;
use common::*;
use solana_signer::Signer;

#[test]
fn pull_reveal_list_buy_and_pvp_end_to_end() {
    let mut w = World::with_banner();
    let a = w.player(100 * UNIT);
    let b = w.player(100 * UNIT);
    let ca = w.mint_character(&a, 1, 8_500);
    assert_eq!(w.character(&ca).tier, 1);
    let cb = w.mint_character(&b, 1, 100);
    w.list(&a, &ca, 40 * UNIT).unwrap();
    w.cancel(&a, &ca).unwrap();
    w.create_challenge(&a, &ca, 10 * UNIT, None).unwrap();
    w.accept_challenge(&b, &ca, &cb).unwrap();
    let battle = battle_pda(&ca);
    while w.exists(&battle) {
        let bt = w.battle(&battle);
        let mover = if bt.to_move == 0 { a.insecure_clone() } else { b.insecure_clone() };
        w.take_turn(&mover, &ca, 0).unwrap();
    }
    assert!(!w.character(&ca).in_battle && !w.character(&cb).in_battle);
    assert_eq!(w.vault_mono(), 1 * UNIT);
    assert_eq!(w.mono(&a.pubkey()) + w.mono(&b.pubkey()), 2 * (GRANT - PULL_PRICE) - UNIT);
}
