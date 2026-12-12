#![allow(dead_code, clippy::result_large_err)]
//! Shared LiteSVM world for the Monomons integration tests.
//!
//! Randomness is the SlotHashes sysvar, which the tests write directly (`set_slot_hashes`).

use anchor_lang::{
    error::ERROR_CODE_OFFSET, prelude::Pubkey, solana_program::instruction::Instruction,
    system_program, AccountDeserialize, AccountSerialize, InstructionData, ToAccountMetas,
};
use anchor_spl::{associated_token, token};
use litesvm::{types::TransactionResult, LiteSVM};
use litesvm_token::{
    get_spl_account,
    spl_token::state::{Account as TokenAccount, Mint},
    CreateAssociatedTokenAccount, CreateMint, MintTo,
};
use monomons_v4::{accounts, errors::MonomonsError, instruction, randomness, state::*, types::*};
use solana_account::Account;
use solana_keypair::Keypair;
use solana_signer::Signer;
use solana_transaction::Transaction;

pub const UNIT: u64 = 1_000_000;
/// 1 MONO = 0.10 USDC.
pub const MONO_PRICE: u64 = 100_000;
pub const GRANT: u64 = 100 * UNIT;
pub const RESALE_FEE_BPS: u16 = 500;
pub const TIMEOUT: u64 = 150;
/// Stardust one wallet can win from PvE per period.
pub const PVE_CAP: u64 = 100 * UNIT;
pub const RAKE_CAP: u64 = 150 * UNIT;

/// The locked wager tables: 10 / 50 / 200 / 1,000 / 3,000 MONO a side at 8 / 7 / 5 / 4 / 3% rake.
pub fn test_tables() -> [Table; TABLES] {
    [(10, 800), (50, 700), (200, 500), (1_000, 400), (3_000, 300)].map(|(stake, rake_bps)| Table { stake: stake * UNIT, rake_bps })
}
pub const PULL_PRICE: u64 = 10 * UNIT;
/// Unix time at the start of every test; banners open at `T0`.
pub const T0: i64 = 1_000_000;
pub const DAY: i64 = 86_400;
pub const START_SLOT: u64 = 1_000;

pub fn pda(seeds: &[&[u8]]) -> Pubkey {
    Pubkey::find_program_address(seeds, &monomons_v4::ID).0
}
pub fn config_pda() -> Pubkey {
    pda(&[b"config"])
}
pub fn mono_mint() -> Pubkey {
    pda(&[b"mono_mint"])
}
pub fn season_vault() -> Pubkey {
    pda(&[b"season_vault"])
}
pub fn banner_pda(id: u64) -> Pubkey {
    pda(&[b"banner", &id.to_le_bytes()])
}
pub fn player_pda(wallet: &Pubkey) -> Pubkey {
    pda(&[b"player", wallet.as_ref()])
}
pub fn pull_pda(randomness: &Pubkey) -> Pubkey {
    pda(&[b"pull", randomness.as_ref()])
}
pub fn character_pda(pull: &Pubkey, i: u8) -> Pubkey {
    pda(&[b"character", pull.as_ref(), &[i]])
}
pub fn loaner_pda(player: &Pubkey, i: u8) -> Pubkey {
    pda(&[b"loaner", player.as_ref(), &[i]])
}
pub fn hero_pda(id: u16) -> Pubkey {
    pda(&[b"hero", &id.to_le_bytes()])
}
pub fn pity_pda(banner: &Pubkey, player: &Pubkey) -> Pubkey {
    pda(&[b"pity", banner.as_ref(), player.as_ref()])
}
pub fn listing_pda(character: &Pubkey) -> Pubkey {
    pda(&[b"listing", character.as_ref()])
}
pub fn enemy_pda(id: u64) -> Pubkey {
    pda(&[b"enemy", &id.to_le_bytes()])
}
pub fn battle_pda(challenger_char: &Pubkey) -> Pubkey {
    pda(&[b"battle", challenger_char.as_ref()])
}
pub fn escrow_pda(battle: &Pubkey) -> Pubkey {
    pda(&[b"battle_escrow", battle.as_ref()])
}
pub fn ata(owner: &Pubkey, mint: &Pubkey) -> Pubkey {
    associated_token::get_associated_token_address(owner, mint)
}

/// A 32-byte VRF value whose single-draw rarity roll (`value[0..8] % 10_000`) is `roll_bps`.
pub fn value_for_roll(roll_bps: u16) -> [u8; 32] {
    let mut v = [7u8; 32];
    v[..8].copy_from_slice(&(roll_bps as u64).to_le_bytes());
    v
}

pub fn assert_error(res: TransactionResult, err: MonomonsError) {
    let code = ERROR_CODE_OFFSET + err as u32;
    match res {
        Ok(_) => panic!("expected {err:?} ({code}), but the transaction succeeded"),
        Err(e) => assert!(
            format!("{:?}", e.err).contains(&format!("Custom({code})")),
            "expected {err:?} ({code}), got {:?}\n{}",
            e.err,
            e.meta.logs.join("\n")
        ),
    }
}

pub struct World {
    pub svm: LiteSVM,
    pub admin: Keypair,
    pub usdc: Pubkey,
    /// The admin's USDC account.
    pub treasury: Pubkey,
}

impl World {
    /// Program loaded, USDC mint and treasury created, nothing initialized.
    pub fn bare() -> Self {
        let mut svm = LiteSVM::new();
        svm.add_program(monomons_v4::ID, include_bytes!("../../../../target/deploy/monomons_v4.so"))
            .unwrap();
        svm.warp_to_slot(START_SLOT);
        let admin = Keypair::new();
        svm.airdrop(&admin.pubkey(), 100_000_000_000).unwrap();
        let usdc = CreateMint::new(&mut svm, &admin).decimals(6).send().unwrap();
        let treasury = CreateAssociatedTokenAccount::new(&mut svm, &admin, &usdc)
            .send()
            .unwrap();
        let mut clock = svm.get_sysvar::<anchor_lang::prelude::Clock>();
        clock.unix_timestamp = T0;
        svm.set_sysvar(&clock);
        World { svm, admin, usdc, treasury }
    }

    /// Initialized with the test constants.
    pub fn new() -> Self {
        let mut w = Self::bare();
        w.initialize(MONO_PRICE, GRANT, RESALE_FEE_BPS).unwrap();
        w
    }

    /// Initialized, the test roster created, and banner 1 live with `test_banner()`.
    pub fn with_banner() -> Self {
        let mut w = Self::new();
        w.create_roster().unwrap();
        w.create_banner(1, test_banner()).unwrap();
        w
    }

    pub fn send(&mut self, payer: &Keypair, accounts: impl ToAccountMetas, data: impl InstructionData) -> TransactionResult {
        self.send_signed(payer, &[], accounts, data)
    }

    pub fn send_signed(
        &mut self,
        payer: &Keypair,
        extra_signers: &[&Keypair],
        accounts: impl ToAccountMetas,
        data: impl InstructionData,
    ) -> TransactionResult {
        self.send_remaining(payer, extra_signers, accounts, &[], data)
    }

    /// `remaining` are appended as writable, non-signer accounts.
    pub fn send_remaining(
        &mut self,
        payer: &Keypair,
        extra_signers: &[&Keypair],
        accounts: impl ToAccountMetas,
        remaining: &[Pubkey],
        data: impl InstructionData,
    ) -> TransactionResult {
        let mut metas = accounts.to_account_metas(None);
        metas.extend(remaining.iter().map(|k| anchor_lang::prelude::AccountMeta::new(*k, false)));
        let ix = Instruction { program_id: monomons_v4::ID, accounts: metas, data: data.data() };
        self.svm.expire_blockhash();
        let mut signers = vec![payer];
        signers.extend_from_slice(extra_signers);
        let tx = Transaction::new_signed_with_payer(&[ix], Some(&payer.pubkey()), &signers, self.svm.latest_blockhash());
        self.svm.send_transaction(tx)
    }

    // ---------- reads ----------

    pub fn slot(&self) -> u64 {
        self.svm.get_sysvar::<anchor_lang::prelude::Clock>().slot
    }
    pub fn warp(&mut self, slots: u64) {
        let s = self.slot() + slots;
        self.svm.warp_to_slot(s);
    }
    pub fn exists(&self, key: &Pubkey) -> bool {
        self.svm.get_account(key).is_some_and(|a| a.lamports > 0)
    }
    pub fn fetch<T: AccountDeserialize>(&self, key: &Pubkey) -> T {
        let acc = self.svm.get_account(key).unwrap_or_else(|| panic!("no account {key}"));
        T::try_deserialize(&mut acc.data.as_slice()).unwrap()
    }
    pub fn config(&self) -> Config {
        self.fetch(&config_pda())
    }
    pub fn banner(&self, id: u64) -> Banner {
        self.fetch(&banner_pda(id))
    }
    pub fn character(&self, key: &Pubkey) -> Character {
        self.fetch(key)
    }
    pub fn battle(&self, key: &Pubkey) -> Battle {
        self.fetch(key)
    }
    pub fn player_record(&self, wallet: &Pubkey) -> Player {
        self.fetch(&player_pda(wallet))
    }
    pub fn token_balance(&self, account: &Pubkey) -> u64 {
        match self.svm.get_account(account) {
            Some(a) if a.lamports > 0 => get_spl_account::<TokenAccount>(&self.svm, account).unwrap().amount,
            _ => 0,
        }
    }
    pub fn mono(&self, wallet: &Pubkey) -> u64 {
        self.token_balance(&ata(wallet, &mono_mint()))
    }
    pub fn usdc_of(&self, wallet: &Pubkey) -> u64 {
        self.token_balance(&ata(wallet, &self.usdc))
    }
    pub fn treasury_usdc(&self) -> u64 {
        self.token_balance(&self.treasury)
    }
    /// MONO in the season vault: marketplace fees and the rake's 40%.
    pub fn season_mono(&self) -> u64 {
        self.token_balance(&season_vault())
    }
    pub fn mono_supply(&self) -> u64 {
        get_spl_account::<Mint>(&self.svm, &mono_mint()).unwrap().supply
    }

    // ---------- wallets ----------

    pub fn wallet(&mut self) -> Keypair {
        let k = Keypair::new();
        self.svm.airdrop(&k.pubkey(), 10_000_000_000).unwrap();
        k
    }

    /// A wallet holding `usdc` base units of USDC (its USDC ATA always exists).
    pub fn funded_wallet(&mut self, usdc: u64) -> Keypair {
        let k = self.wallet();
        let account = CreateAssociatedTokenAccount::new(&mut self.svm, &k, &self.usdc).send().unwrap();
        if usdc > 0 {
            MintTo::new(&mut self.svm, &self.admin, &self.usdc, &account, usdc).send().unwrap();
        }
        k
    }

    /// A registered wallet holding the starter grant and `usdc` USDC.
    pub fn player(&mut self, usdc: u64) -> Keypair {
        let k = self.funded_wallet(usdc);
        self.register(&k).unwrap();
        k
    }

    // ---------- randomness ----------

    /// An unused key to seed a pull.
    pub fn new_randomness(&mut self) -> Pubkey {
        Pubkey::new_unique()
    }

    /// The block for `target` is produced with `hash`, and the clock moves past it if needed.
    pub fn produce_slot(&mut self, target: u64, hash: [u8; 32]) {
        if self.slot() <= target {
            self.warp(target + 1 - self.slot());
        }
        self.set_slot_hashes(&[(target, hash)]);
    }

    /// The pull seeded by `key` becomes revealable with its target slot's hash set to `hash`.
    pub fn reveal_randomness(&mut self, key: &Pubkey, hash: [u8; 32]) {
        let target = self.pull_account(key).target_slot;
        self.produce_slot(target, hash);
    }

    /// The value `reveal` reads for the pull seeded by `key` once its target slot's hash is `hash`.
    pub fn pull_value(&self, key: &Pubkey, hash: [u8; 32]) -> [u8; 32] {
        solana_sha256_hasher::hashv(&[&hash, pull_pda(key).as_ref()]).to_bytes()
    }

    // ---------- IX-01 .. IX-04 ----------

    pub fn initialize(&mut self, mono_price: u64, starter_grant: u64, resale_fee_bps: u16) -> TransactionResult {
        self.initialize_with_tables(mono_price, starter_grant, resale_fee_bps, test_tables())
    }

    pub fn initialize_with_tables(&mut self, mono_price: u64, starter_grant: u64, resale_fee_bps: u16, tables: [Table; TABLES]) -> TransactionResult {
        let admin = self.admin.insecure_clone();
        let accounts = accounts::Initialize {
            admin: admin.pubkey(),
            config: config_pda(),
            mono_mint: mono_mint(),
            season_vault: season_vault(),
            usdc_mint: self.usdc,
            treasury: self.treasury,
            token_program: token::ID,
            system_program: system_program::ID,
        };
        self.send(&admin, accounts, instruction::Initialize {
                mono_price,
                starter_grant,
                resale_fee_bps,
                turn_timeout_slots: TIMEOUT,
                pve_cap: PVE_CAP,
                tables,
                rake_cap: RAKE_CAP,
            },
        )
    }

    pub fn register(&mut self, player: &Keypair) -> TransactionResult {
        let loaners: Vec<Pubkey> = match self.config().loaners {
            Some(_) => (0..3u8).map(|i| loaner_pda(&player.pubkey(), i)).collect(),
            None => vec![],
        };
        self.register_with(player, &loaners)
    }

    pub fn register_with(&mut self, player: &Keypair, remaining: &[Pubkey]) -> TransactionResult {
        let accounts = accounts::Register {
            player: player.pubkey(),
            config: config_pda(),
            player_record: player_pda(&player.pubkey()),
            mono_mint: mono_mint(),
            player_mono: ata(&player.pubkey(), &mono_mint()),
            token_program: token::ID,
            associated_token_program: associated_token::ID,
            system_program: system_program::ID,
        };
        self.send_remaining(player, &[], accounts, remaining, instruction::Register {})
    }

    pub fn buy_mono(&mut self, player: &Keypair, amount: u64) -> TransactionResult {
        let treasury = self.treasury;
        self.buy_mono_with_treasury(player, amount, treasury)
    }

    pub fn buy_mono_with_treasury(&mut self, player: &Keypair, amount: u64, treasury: Pubkey) -> TransactionResult {
        let accounts = accounts::BuyMono {
            player: player.pubkey(),
            config: config_pda(),
            player_usdc: ata(&player.pubkey(), &self.usdc),
            treasury,
            mono_mint: mono_mint(),
            player_mono: ata(&player.pubkey(), &mono_mint()),
            token_program: token::ID,
        };
        self.send(player, accounts, instruction::BuyMono { amount })
    }

    // ---------- IX-07 .. IX-09 ----------

    pub fn list(&mut self, owner: &Keypair, character: &Pubkey, price: u64) -> TransactionResult {
        let accounts = accounts::List {
            owner: owner.pubkey(),
            character: *character,
            listing: listing_pda(character),
            system_program: system_program::ID,
        };
        self.send(owner, accounts, instruction::List { price })
    }

    pub fn cancel(&mut self, seller: &Keypair, character: &Pubkey) -> TransactionResult {
        let accounts = accounts::Cancel {
            seller: seller.pubkey(),
            character: *character,
            listing: listing_pda(character),
        };
        self.send(seller, accounts, instruction::Cancel {})
    }

    /// `seller` is whoever the buyer names as the seller (normally the listing's seller).
    pub fn buy(&mut self, buyer: &Keypair, character: &Pubkey, seller: &Pubkey, expected_price: u64) -> TransactionResult {
        self.buy_with_vault(buyer, character, seller, expected_price, season_vault())
    }

    pub fn buy_with_vault(&mut self, buyer: &Keypair, character: &Pubkey, seller: &Pubkey, expected_price: u64, season_vault: Pubkey) -> TransactionResult {
        self.buy_paying(buyer, character, seller, expected_price, season_vault, ata(seller, &mono_mint()))
    }

    /// Like `buy`, but names the token account the seller's share is sent to.
    pub fn buy_paying(&mut self, buyer: &Keypair, character: &Pubkey, seller: &Pubkey, expected_price: u64, season_vault: Pubkey, seller_mono: Pubkey) -> TransactionResult {
        let accounts = accounts::Buy {
            buyer: buyer.pubkey(),
            config: config_pda(),
            character: *character,
            listing: listing_pda(character),
            seller: *seller,
            mono_mint: mono_mint(),
            buyer_mono: ata(&buyer.pubkey(), &mono_mint()),
            seller_mono,
            season_vault,
            token_program: token::ID,
        };
        self.send(buyer, accounts, instruction::Buy { expected_price })
    }

    // ---------- v4: heroes and banners ----------

    pub fn create_hero(&mut self, id: u16, def: HeroInput) -> TransactionResult {
        let admin = self.admin.insecure_clone();
        self.create_hero_as(&admin, id, def)
    }

    pub fn create_hero_as(&mut self, signer: &Keypair, id: u16, def: HeroInput) -> TransactionResult {
        let accounts = accounts::CreateHero {
            admin: signer.pubkey(),
            config: config_pda(),
            hero: hero_pda(id),
            system_program: system_program::ID,
        };
        self.send(signer, accounts, instruction::CreateHero { hero_id: id, def })
    }

    /// The heroes of `test_roster()` plus the PvE enemy hero 901.
    pub fn create_roster(&mut self) -> TransactionResult {
        for (id, def) in test_roster() {
            self.create_hero(id, def)?;
        }
        Ok(Default::default())
    }

    pub fn create_banner(&mut self, banner_id: u64, input: BannerInput) -> TransactionResult {
        let admin = self.admin.insecure_clone();
        self.create_banner_as(&admin, banner_id, input)
    }

    pub fn create_banner_as(&mut self, signer: &Keypair, banner_id: u64, input: BannerInput) -> TransactionResult {
        let heroes: Vec<Pubkey> = input.slots.iter().map(|s| hero_pda(s.hero_id)).collect();
        self.create_banner_with_heroes(signer, banner_id, input, &heroes)
    }

    pub fn create_banner_with_heroes(&mut self, signer: &Keypair, banner_id: u64, input: BannerInput, heroes: &[Pubkey]) -> TransactionResult {
        let accounts = accounts::CreateBanner {
            admin: signer.pubkey(),
            config: config_pda(),
            banner: banner_pda(banner_id),
            system_program: system_program::ID,
        };
        self.send_remaining(signer, &[], accounts, heroes, instruction::CreateBanner { banner_id, input })
    }

    pub fn hero(&self, id: u16) -> HeroDef {
        self.fetch(&hero_pda(id))
    }
    pub fn pity(&self, banner_id: u64, player: &Pubkey) -> Pity {
        self.fetch(&pity_pda(&banner_pda(banner_id), player))
    }
    pub fn pull_account(&self, randomness: &Pubkey) -> Pull {
        self.fetch(&pull_pda(randomness))
    }

    // ---------- v4: pull, reveal, abandon ----------

    pub fn pull(&mut self, player: &Keypair, banner_id: u64, randomness: &Pubkey, count: u8) -> TransactionResult {
        self.pull_paying(player, banner_id, randomness, count, Currency::Mono)
    }

    pub fn pull_paying(&mut self, player: &Keypair, banner_id: u64, randomness: &Pubkey, count: u8, pay: Currency) -> TransactionResult {
        let banner = banner_pda(banner_id);
        let accounts = accounts::PullCtx {
            player: player.pubkey(),
            config: config_pda(),
            player_record: player_pda(&player.pubkey()),
            banner,
            pity: pity_pda(&banner, &player.pubkey()),
            pull: pull_pda(randomness),
            randomness_account: *randomness,
            mono_mint: mono_mint(),
            player_mono: ata(&player.pubkey(), &mono_mint()),
            token_program: token::ID,
            system_program: system_program::ID,
        };
        self.send(player, accounts, instruction::Pull { count, pay })
    }

    pub fn claim_missions(&mut self, player: &Keypair) -> TransactionResult {
        let accounts = accounts::ClaimMissions { player: player.pubkey(), config: config_pda(), player_record: player_pda(&player.pubkey()) };
        self.send(player, accounts, instruction::ClaimMissions {})
    }

    pub fn reveal(&mut self, revealer: &Keypair, puller: &Pubkey, banner_id: u64, randomness: &Pubkey) -> TransactionResult {
        let count = self.pull_account(randomness).count;
        let chars: Vec<Pubkey> = (0..count).map(|i| character_pda(&pull_pda(randomness), i)).collect();
        self.reveal_with(revealer, puller, banner_id, randomness, &chars)
    }

    pub fn reveal_with(&mut self, revealer: &Keypair, puller: &Pubkey, banner_id: u64, randomness: &Pubkey, chars: &[Pubkey]) -> TransactionResult {
        let banner = banner_pda(banner_id);
        let accounts = accounts::Reveal {
            revealer: revealer.pubkey(),
            puller: *puller,
            banner,
            pity: pity_pda(&banner, puller),
            pull: pull_pda(randomness),
            randomness_account: *randomness,
            system_program: system_program::ID,
            slot_hashes: randomness::SLOT_HASHES,
        };
        self.send_remaining(revealer, &[], accounts, chars, instruction::Reveal {})
    }

    /// Replaces the SlotHashes sysvar with `entries`, as `(slot, hash)` pairs, newest first.
    pub fn set_slot_hashes(&mut self, entries: &[(u64, [u8; 32])]) {
        let entries: Vec<_> = entries.iter().map(|(s, h)| (*s, solana_hash::Hash::new_from_array(*h))).collect();
        self.svm.set_sysvar(&solana_slot_hashes::SlotHashes::new(&entries));
    }

    pub fn forfeit_pull(&mut self, caller: &Keypair, player: &Pubkey, banner_id: u64, ticket: &Pubkey) -> TransactionResult {
        let banner = banner_pda(banner_id);
        let accounts = accounts::ForfeitPull {
            pull: pull_pda(ticket),
            player: *player,
            banner,
            pity: pity_pda(&banner, &self.pull_account(ticket).player),
            slot_hashes: randomness::SLOT_HASHES,
        };
        self.send(caller, accounts, instruction::ForfeitPull {})
    }

    pub fn reroll_pull(&mut self, caller: &Keypair, ticket: &Pubkey) -> TransactionResult {
        let accounts = accounts::RerollPull { pull: pull_pda(ticket), slot_hashes: randomness::SLOT_HASHES };
        self.send(caller, accounts, instruction::RerollPull {})
    }

    /// Pull `count`, the target slot's hash is `hash`, the player reveals. Returns the pull's randomness account.
    pub fn pull_and_reveal(&mut self, player: &Keypair, banner_id: u64, count: u8, value: [u8; 32]) -> Pubkey {
        let rnd = self.new_randomness();
        self.pull(player, banner_id, &rnd, count).unwrap();
        self.reveal_randomness(&rnd, value);
        let revealer = player.insecure_clone();
        self.reveal(&revealer, &player.pubkey(), banner_id, &rnd).unwrap();
        rnd
    }

    /// Writes a Character of `hero_id` straight into the SVM, so battle tests pick their heroes.
    pub fn grant_character(&mut self, owner: &Pubkey, hero_id: u16) -> Pubkey {
        let key = Pubkey::new_unique();
        let c = Character { owner: *owner, banner: banner_pda(1), hero_id, serial: 1, listed: false, in_battle: false, constellation: 0, loaner: false, bump: 255, soulbound: false };
        let mut data = vec![];
        c.try_serialize(&mut data).unwrap();
        let lamports = self.svm.minimum_balance_for_rent_exemption(data.len());
        self.svm
            .set_account(key, Account { lamports, data, owner: monomons_v4::ID, executable: false, rent_epoch: 0 })
            .unwrap();
        key
    }

    // ---------- v4: constellations and loaners ----------

    /// Rewrites a Character in place, so tests pick constellation, banner or flags directly.
    pub fn edit_character(&mut self, key: &Pubkey, f: impl FnOnce(&mut Character)) {
        let mut c = self.character(key);
        f(&mut c);
        let mut acc = self.svm.get_account(key).unwrap();
        let mut data = vec![];
        c.try_serialize(&mut data).unwrap();
        acc.data[..data.len()].copy_from_slice(&data);
        self.svm.set_account(*key, acc).unwrap();
    }

    /// Pretends `n` copies of `hero_id` were minted from banner `banner_id` (grant_character skips the deck).
    pub fn set_minted(&mut self, banner_id: u64, hero_id: u16, n: u32) {
        let key = banner_pda(banner_id);
        let mut b = self.banner(banner_id);
        b.slots_mut().iter_mut().find(|s| s.hero_id == hero_id).unwrap().minted = n;
        let mut acc = self.svm.get_account(&key).unwrap();
        let mut data = vec![];
        b.try_serialize(&mut data).unwrap();
        acc.data[..data.len()].copy_from_slice(&data);
        self.svm.set_account(key, acc).unwrap();
    }

    pub fn set_loaners(&mut self, ids: [u16; 3]) -> TransactionResult {
        let admin = self.admin.insecure_clone();
        self.set_loaners_as(&admin, ids)
    }

    pub fn set_loaners_as(&mut self, signer: &Keypair, ids: [u16; 3]) -> TransactionResult {
        let heroes: Vec<Pubkey> = ids.iter().map(|id| hero_pda(*id)).collect();
        let accounts = accounts::SetLoaners { admin: signer.pubkey(), config: config_pda() };
        self.send_remaining(signer, &[], accounts, &heroes, instruction::SetLoaners { hero_ids: ids })
    }

    /// `banner` is the duplicate's banner account.
    pub fn ascend_with(&mut self, owner: &Keypair, main: &Pubkey, dup: &Pubkey, banner: &Pubkey) -> TransactionResult {
        let accounts = accounts::Ascend { owner: owner.pubkey(), main: *main, dup: *dup, banner: *banner };
        self.send(owner, accounts, instruction::Ascend {})
    }

    pub fn fuse(&mut self, owner: &Keypair, keep: &Pubkey, dup: &Pubkey) -> TransactionResult {
        let banner = self.character(dup).banner;
        let accounts = accounts::Fuse {
            owner: owner.pubkey(),
            config: config_pda(),
            player_record: player_pda(&owner.pubkey()),
            keep: *keep,
            dup: *dup,
            banner: if banner == Pubkey::default() { banner_pda(1) } else { banner },
        };
        self.send(owner, accounts, instruction::Fuse {})
    }

    pub fn set_fuse_reward(&mut self, signer: &Keypair, reward: [u16; 3]) -> TransactionResult {
        let accounts = accounts::SetFuseReward { admin: signer.pubkey(), config: config_pda() };
        self.send(signer, accounts, instruction::SetFuseReward { reward })
    }

    pub fn ascend(&mut self, owner: &Keypair, main: &Pubkey, dup: &Pubkey) -> TransactionResult {
        let banner = self.character(dup).banner;
        let banner = if banner == Pubkey::default() { banner_pda(1) } else { banner };
        self.ascend_with(owner, main, dup, &banner)
    }

    // ---------- v4: battles ----------

    pub fn create_enemy(&mut self, enemy_id: u64, hero_id: u16, reward: u64, max_rarity: Rarity) -> TransactionResult {
        let admin = self.admin.insecure_clone();
        self.create_enemy_as(&admin, enemy_id, hero_id, reward, max_rarity)
    }

    pub fn create_enemy_as(&mut self, signer: &Keypair, enemy_id: u64, hero_id: u16, reward: u64, max_rarity: Rarity) -> TransactionResult {
        let accounts = accounts::CreateEnemy {
            admin: signer.pubkey(),
            config: config_pda(),
            hero: hero_pda(hero_id),
            enemy: enemy_pda(enemy_id),
            system_program: system_program::ID,
        };
        self.send(signer, accounts, instruction::CreateEnemy { enemy_id, hero_id, reward, max_rarity })
    }

    pub fn create_challenge(&mut self, challenger: &Keypair, character: &Pubkey, wager: u64, target: Option<Pubkey>) -> TransactionResult {
        let battle = battle_pda(character);
        let accounts = accounts::CreateChallenge {
            challenger: challenger.pubkey(),
            config: config_pda(),
            character: *character,
            battle,
            escrow: escrow_pda(&battle),
            mono_mint: mono_mint(),
            challenger_mono: ata(&challenger.pubkey(), &mono_mint()),
            token_program: token::ID,
            system_program: system_program::ID,
        };
        self.send(challenger, accounts, instruction::CreateChallenge { wager, target })
    }

    pub fn cancel_challenge(&mut self, signer: &Keypair, challenger_char: &Pubkey) -> TransactionResult {
        let battle = battle_pda(challenger_char);
        let accounts = accounts::CancelChallenge {
            challenger: signer.pubkey(),
            config: config_pda(),
            battle,
            escrow: escrow_pda(&battle),
            mono_mint: mono_mint(),
            season_vault: season_vault(),
            character: *challenger_char,
            challenger_mono: ata(&signer.pubkey(), &mono_mint()),
            token_program: token::ID,
        };
        self.send(signer, accounts, instruction::CancelChallenge {})
    }

    pub fn hero_of(&self, character: &Pubkey) -> Pubkey {
        hero_pda(self.character(character).hero_id)
    }

    pub fn accept_challenge(&mut self, accepter: &Keypair, challenger_char: &Pubkey, character: &Pubkey) -> TransactionResult {
        let battle = battle_pda(challenger_char);
        let accounts = accounts::AcceptChallenge {
            accepter: accepter.pubkey(),
            config: config_pda(),
            battle,
            escrow: escrow_pda(&battle),
            challenger_char: *challenger_char,
            challenger_hero: self.hero_of(challenger_char),
            character: *character,
            hero: self.hero_of(character),
            accepter_mono: ata(&accepter.pubkey(), &mono_mint()),
            token_program: token::ID,
        };
        self.send(accepter, accounts, instruction::AcceptChallenge {})
    }

    pub fn take_turn(&mut self, player: &Keypair, challenger_char: &Pubkey, mv: Move) -> TransactionResult {
        let battle_key = battle_pda(challenger_char);
        let b = self.battle(&battle_key);
        let has_opp = b.opponent_char != Pubkey::default();
        let accounts = accounts::TakeTurn {
            player: player.pubkey(),
            config: config_pda(),
            battle: battle_key,
            escrow: escrow_pda(&battle_key),
            mono_mint: mono_mint(),
            season_vault: season_vault(),
            challenger_char: b.challenger_char,
            opponent_char: has_opp.then_some(b.opponent_char),
            challenger_hero: self.hero_of(&b.challenger_char),
            opponent_hero: has_opp.then(|| self.hero_of(&b.opponent_char)),
            challenger_mono: ata(&b.challenger, &mono_mint()),
            opponent_mono: has_opp.then(|| ata(&b.opponent, &mono_mint())),
            challenger: b.challenger,
            token_program: token::ID,
        };
        self.send(player, accounts, instruction::TakeTurn { mv })
    }

    pub fn start_pve(&mut self, player: &Keypair, character: &Pubkey, enemy_id: u64) -> TransactionResult {
        let battle = battle_pda(character);
        let enemy: Enemy = self.fetch(&enemy_pda(enemy_id));
        let accounts = accounts::StartPve {
            player: player.pubkey(),
            config: config_pda(),
            player_record: player_pda(&player.pubkey()),
            character: *character,
            hero: self.hero_of(character),
            enemy: enemy_pda(enemy_id),
            enemy_hero: hero_pda(enemy.hero_id),
            battle,
            system_program: system_program::ID,
        };
        self.send(player, accounts, instruction::StartPve {})
    }

    pub fn commit_pve_turn(&mut self, player: &Keypair, character: &Pubkey, mv: Move) -> TransactionResult {
        let accounts = accounts::CommitPveTurn {
            player: player.pubkey(),
            config: config_pda(),
            battle: battle_pda(character),
            character: *character,
            hero: self.hero_of(character),
        };
        self.send(player, accounts, instruction::CommitPveTurn { mv })
    }

    /// `sysvar` is the account passed as SlotHashes (normally `randomness::SLOT_HASHES`).
    pub fn resolve_pve_turn(&mut self, resolver: &Keypair, character: &Pubkey, sysvar: &Pubkey) -> TransactionResult {
        let battle_key = battle_pda(character);
        let b = self.battle(&battle_key);
        let enemy: Enemy = self.fetch(&b.enemy);
        let accounts = accounts::ResolvePveTurn {
            resolver: resolver.pubkey(),
            config: config_pda(),
            battle: battle_key,
            slot_hashes: *sysvar,
            player_record: player_pda(&b.challenger),
            character: b.challenger_char,
            hero: self.hero_of(&b.challenger_char),
            enemy: b.enemy,
            enemy_hero: hero_pda(enemy.hero_id),
            challenger: b.challenger,
        };
        self.send(resolver, accounts, instruction::ResolvePveTurn {})
    }

    /// One full PvE round: commit `mv`, the target slot's hash is `hash`, then the player resolves.
    pub fn pve_round(&mut self, player: &Keypair, character: &Pubkey, mv: Move, hash: [u8; 32]) -> TransactionResult {
        self.commit_pve_turn(player, character, mv)?;
        let target = self.battle(&battle_pda(character)).pending_target_slot;
        self.produce_slot(target, hash);
        let resolver = player.insecure_clone();
        self.resolve_pve_turn(&resolver, character, &randomness::SLOT_HASHES)
    }

    pub fn claim_timeout(&mut self, claimer: &Keypair, challenger_char: &Pubkey) -> TransactionResult {
        let battle_key = battle_pda(challenger_char);
        let b = self.battle(&battle_key);
        let pvp = b.mode == Mode::Pvp;
        let accounts = accounts::ClaimTimeout {
            claimer: claimer.pubkey(),
            config: config_pda(),
            battle: battle_key,
            escrow: pvp.then(|| escrow_pda(&battle_key)),
            mono_mint: mono_mint(),
            season_vault: season_vault(),
            challenger_char: b.challenger_char,
            challenger_mono: pvp.then(|| ata(&b.challenger, &mono_mint())),
            opponent_char: pvp.then_some(b.opponent_char),
            opponent_mono: pvp.then(|| ata(&b.opponent, &mono_mint())),
            challenger: b.challenger,
            token_program: token::ID,
        };
        self.send(claimer, accounts, instruction::ClaimTimeout {})
    }
}

pub fn match_escrow_pda(arena_match: &Pubkey) -> Pubkey {
    pda(&[b"match_escrow", arena_match.as_ref()])
}

pub fn create_match_accounts(creator: &Pubkey, arena_match: Pubkey) -> accounts::CreateMatch {
    accounts::CreateMatch {
        creator: *creator,
        config: config_pda(),
        arena_match,
        escrow: match_escrow_pda(&arena_match),
        mono_mint: mono_mint(),
        creator_mono: ata(creator, &mono_mint()),
        token_program: token::ID,
        system_program: system_program::ID,
    }
}

pub fn join_match_accounts(joiner: &Pubkey, arena_match: Pubkey) -> accounts::JoinMatch {
    accounts::JoinMatch {
        joiner: *joiner,
        arena_match,
        escrow: match_escrow_pda(&arena_match),
        joiner_mono: ata(joiner, &mono_mint()),
        token_program: token::ID,
    }
}

pub fn cancel_match_accounts(creator: &Pubkey, arena_match: Pubkey) -> accounts::CancelMatch {
    accounts::CancelMatch {
        creator: *creator,
        arena_match,
        config: config_pda(),
        escrow: match_escrow_pda(&arena_match),
        mono_mint: mono_mint(),
        season_vault: season_vault(),
        creator_mono: ata(creator, &mono_mint()),
        token_program: token::ID,
    }
}

/// A ranked (unstaked) match passes no escrow or MONO accounts.
pub fn close_match_accounts(m: &Match, arena_match: Pubkey) -> accounts::CloseMatch {
    let staked = m.stake > 0;
    accounts::CloseMatch {
        arena_match,
        payer: m.payer,
        config: config_pda(),
        mono_mint: mono_mint(),
        season_vault: season_vault(),
        escrow: (!m.ranked).then(|| match_escrow_pda(&arena_match)),
        mono0: staked.then(|| ata(&m.players[0], &mono_mint())),
        mono1: staked.then(|| ata(&m.players[1], &mono_mint())),
        token_program: token::ID,
    }
}

// ---------- v4 fixtures ----------

fn st(hp: u16, atk: u16, def: u16, spd: u16) -> Stats {
    Stats { hp, atk, def, spd }
}
const N: Effect = Effect::None;
fn dmg(p: u16) -> Effect {
    Effect::Damage { pct_atk: p, pierce_bps: 0, lifesteal_bps: 0 }
}
fn ab(cooldown: u8, cost: u8, effects: [Effect; 3]) -> Ability {
    Ability { cooldown, cost, effects }
}
fn kit(skill: (u8, [Effect; 3]), burst: (u8, [Effect; 3])) -> Kit {
    Kit { basic: ab(0, 0, [dmg(100), N, N]), skill: ab(skill.0, 0, skill.1), burst: ab(0, burst.0, burst.1) }
}

/// Hero ids from DESIGN-v4 section 4, plus enemy hero 901.
pub fn test_roster() -> Vec<(u16, HeroInput)> {
    use Rarity::*;
    let dot = |p, t| Effect::Dot { pct_atk: p, turns: t };
    let heal = |p| Effect::Heal { pct_max_hp: p };
    let sh = |p| Effect::Shield { pct_max_hp: p };
    let def_up = Effect::Modify { target: Who::Me, stat: BuffStat::Def, bps: 4000, turns: 2 };
    let pierce = Effect::Damage { pct_atk: 220, pierce_bps: 5000, lifesteal_bps: 0 };
    let h = |r, s, k| HeroInput { rarity: r, stats: s, kit: k, constellations: test_constellations(), element: Element::Fire };
    vec![
        (101, h(Five, st(130, 24, 14, 16), kit((2, [dmg(80), dot(40, 3), N]), (80, [dmg(150), dot(80, 3), N])))),
        (102, h(Five, st(175, 17, 26, 9), kit((3, [sh(25), def_up, N]), (100, [dmg(120), Effect::Stun { turns: 1 }, sh(20)])))),
        (103, h(Five, st(112, 28, 10, 24), kit((2, [dmg(70), Effect::ExtraTurn, N]), (70, [pierce, N, N])))),
        (201, h(Four, st(140, 22, 9, 12), kit((2, [dmg(160), N, N]), (60, [dmg(120), N, N])))),
        (301, h(Three, st(92, 14, 9, 13), kit((2, [dot(50, 2), dmg(50), N]), (100, [dmg(150), N, N])))),
        (302, h(Three, st(120, 9, 16, 5), kit((3, [sh(20), N, N]), (100, [dmg(100), sh(20), N])))),
        (901, h(Three, st(100, 12, 10, 8), kit((3, [heal(15), N, N]), (100, [dmg(120), N, N])))),
    ]
}

/// Six small bonuses every `test_roster` hero can afford: C1 +3% HP, C2 +3% ATK, C3 skill cooldown -1,
/// C4 +3% DEF, C5 burst cost -10, C6 +5% effect power.
pub fn test_constellations() -> [Bonus; 6] {
    [
        Bonus::Stat { stat: StatKind::Hp, bps: 300 },
        Bonus::Stat { stat: StatKind::Atk, bps: 300 },
        Bonus::Cooldown,
        Bonus::Stat { stat: StatKind::Def, bps: 300 },
        Bonus::EnergyCost { amount: 10 },
        Bonus::EffectPct { bps: 500 },
    ]
}

pub const FEATURED: u16 = 101;

/// 5★ 101 (featured), 102, 103; 4★ 201; 3★ 301, 302. 10 MONO a pull, open for a day from `T0`.
pub fn test_banner() -> BannerInput {
    let slot = |hero_id, supply| SlotInput { hero_id, supply };
    BannerInput {
        price: PULL_PRICE,
        start_ts: T0,
        end_ts: T0 + DAY,
        featured: Some(FEATURED),
        slots: vec![slot(101, 6), slot(102, 4), slot(103, 4), slot(201, 40), slot(301, 100), slot(302, 50)],
        accepts_soft: true,
        odds: Odds::MAIN,
    }
}
