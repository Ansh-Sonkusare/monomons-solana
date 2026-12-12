use anchor_lang::prelude::*;

#[error_code]
pub enum MonomonsError {
    AlreadyInitialized,
    FeeTooHigh,
    NotAdmin,
    AlreadyRegistered,
    NotEnoughUsdc,
    WrongTreasury,
    /// `buy_mono` rounds the USDC cost down; an amount that rounds to 0 USDC is refused.
    ZeroCost,
    SoldOut,
    NotEnoughMono,
    WrongPuller,
    RandomnessNotReady,
    AlreadyRevealed,
    NotOwner,
    AlreadyListed,
    ZeroPrice,
    NotSeller,
    PriceChanged,
    BuyingOwnListing,
    NotListed,
    CharacterListed,
    AlreadyInBattle,
    ZeroWager,
    NotChallenger,
    NotOpen,
    NotTarget,
    OwnChallenge,
    NotYourTurn,
    TurnExpired,
    NotActive,
    WagerOutOfRange,
    WrongRandomness,
    NotAwaitingRandomness,
    SkillOnCooldown,
    NotEnoughEnergy,
    /// The duel is already decided (KO or turn cap).
    BattleOver,
    /// A hero kit or stat block breaks the rules in `validate`.
    BadAbility,
    /// Banner roster is empty, too big, duplicated, zero-supply or has a bad featured hero.
    BadRoster,
    /// A HeroDef account does not match the expected hero id.
    WrongHeroDef,
    /// `end_ts` must be after `start_ts`.
    BadWindow,
    BadPullCount,
    BannerNotOpen,
    /// The player already has an unrevealed pull on this banner.
    PullInFlight,
    /// A character account passed to reveal is not the PDA for its index.
    WrongCharacterAccount,
    /// The hero's rarity is above the enemy's `max_rarity`.
    RarityTooHigh,
    NotExpired,
    /// The account passed for a battle side does not match the battle.
    WrongBattleAccount,
    /// A hero's six constellation bonuses break the rules in `validate`.
    BadConstellation,
    /// `ascend` needs two Characters of the same hero.
    NotSameHero,
    /// `ascend` was given one Character as both main and duplicate.
    SameCharacter,
    /// The Character is already at C6.
    MaxConstellation,
    /// Loaner Characters cannot be listed, wagered in PvP or ascended.
    LoanerLocked,
    /// `set_loaners` needs three distinct, existing 3★ heroes.
    BadLoaners,
    /// The banner passed to `ascend` is not the duplicate's banner.
    WrongBanner,
    /// The signer is neither a player of the match nor its session key.
    NotInMatch,
    WrongPhase,
    AlreadyCommitted,
    /// The signer's commit or reveal window has closed.
    PhaseExpired,
    /// The revealed value and salt don't hash to this side's commitment.
    BadReveal,
    /// A bring is 3 to 6 Character and HeroDef pairs.
    BadBring,
    /// The two players' wallets and session keys must not overlap.
    BadSession,
    BadSwitch,
    /// The SlotHashes target slot was skipped (no block); `reroll_pull` gives the pull a new target.
    TargetSkipped,
    /// The SlotHashes target slot has aged out of the sysvar; the pull can only be forfeited.
    RandomnessExpired,
    /// `reroll_pull` needs a target slot the sysvar proves was skipped.
    NotSkipped,
    /// A ranked match must be rated before it closes.
    NotRated,
    AlreadyRated,
    NotRanked,
    /// The season has not started, or no longer pairs matches.
    SeasonClosed,
    /// The queue account's bucket is not the player's rating bucket.
    WrongBucket,
    QueueFull,
    /// The player is already queued or in an unrated ranked match.
    Busy,
    NotQueued,
    /// The queue entry has not expired, so only its player may remove it.
    NotYourEntry,
    /// The accounts passed to `join_queue` or `pair_queue` are not the pair the queue rules choose.
    WrongPair,
    /// A profile passed does not belong to this match or season.
    WrongProfile,
    /// Nonces with the top bit set belong to ranked matches.
    RankedNonce,
    /// This banner takes MONO only.
    SoftNotAccepted,
    NotEnoughStardust,
    /// `claim_missions` already paid this period.
    MissionsClaimed,
    /// A banner's odds: base 5★ rate > 0, base 5★ + 4★ ≤ 100%, 1 ≤ soft5 ≤ hard5, featured ≤ 100%.
    BadOdds,
    /// A wager must be one of the config's table stakes.
    NotATableStake,
    /// A table needs a stake > 0 and a rake of at most 20%.
    BadTables,
    AlreadyOwned,
    /// The cosmetic is not sold for that currency.
    NotForSale,
    NotEnoughShards,
    /// Season rewards pay once, after the season and its grace end.
    SeasonNotOver,
    AlreadyPaid,
    /// A reward account is not the MONO account of the matching leaderboard row.
    WrongRewardAccount,
    /// A Character from a Stardust pull can't be listed.
    Soulbound,
    /// The season's grace has ended: its board is final.
    SeasonFinal,
    /// A later season has ended, so this one can no longer pay.
    SeasonExpired,
    /// Another wallet holds this name, compared case-insensitively.
    NameTaken,
    /// A name is 3 to 16 of `[A-Za-z0-9_]` and does not start or end with `_`.
    BadName,
    NameReserved,
    /// The wallet already holds a name; release it first.
    AlreadyNamed,
}
