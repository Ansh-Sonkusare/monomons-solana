// Every number here comes from the program (programs/monomons-v4/src), README.md or docs/DESIGN-v4-arena.md.
// If the program's constants change, change them here too. The element chart and tier table are read from the app's own copies.

export type ScreenName = "Summon" | "Collection" | "Arena" | "Match" | "Ranked" | "Shop" | "Wallet";
export type Diagram = "elements" | "lockin" | "tiers";

export type CodexPage = {
  id: string;
  title: string;
  kicker: string;
  /** File in /tutorial/, or null when the page's picture is a diagram. */
  art: string | null;
  alt: string;
  lead: string;
  points: readonly string[];
  /** Short number cards shown under the text. */
  facts: readonly (readonly [label: string, value: string])[];
  diagram?: Diagram;
};

export const CODEX: readonly [CodexPage, ...CodexPage[]] = [
  {
    id: "start", title: "Wallet and first steps", kicker: "Getting started", art: "wallet.png",
    alt: "An iron-bound treasure chest with a golden key floating above it",
    lead: "Monomons runs on Solana devnet. Everything you own is an account on chain, and the money is free test money.",
    points: [
      "Connect a wallet, or play instantly with the burner wallet. The burner is a key kept in this browser, so no extension is needed.",
      "Devnet SOL pays network fees. Test USDC only buys MONO.",
      "MONO is the game token. 1 MONO costs 0.10 USDC. Summons, market sales and match stakes all use MONO.",
      "Register once. It creates your player record and lends you three free loaner heroes, so you can fight before you summon anything.",
    ],
    facts: [["MONO price", "0.10 USDC"], ["Loaner heroes", "3, free"], ["Fees", "devnet SOL"]],
  },
  {
    id: "summon", title: "Summoning and pity", kicker: "Summon", art: "summon.png",
    alt: "A golden egg rising above a stone altar and a glowing summoning circle",
    lead: "A banner is a deck with a fixed number of cards. Each summon draws from the cards left in that deck.",
    points: [
      "The main banner costs 10 MONO or 10 Stardust per summon. A x10 summon is one request and costs ten times the price.",
      "A summon has a 0.6% base chance of a 5-star. From summon 74 the chance rises 6 points with every summon. Summon 90 is a guaranteed 5-star, called hard pity.",
      "A 5-star is the featured hero 50% of the time. If you miss the 50/50, your next 5-star is the featured hero.",
      "A 4-star or better is guaranteed within every 10 summons. The Pity meter on the Summon screen shows your count.",
      "The premium banner costs 12 MONO, takes MONO only, has a 1.2% base chance, soft pity from 50 and hard pity at 70. Every 5-star on it is the featured hero.",
    ],
    facts: [["Hard pity", "summon 90"], ["Soft pity", "from 74"], ["Featured", "50/50"]],
  },
  {
    id: "stardust", title: "Stardust and soulbound heroes", kicker: "Free currency", art: "stardust.png",
    alt: "Golden stardust falling into a stone chalice in a dark cathedral",
    lead: "Stardust is a free counter on your player record. It is not a token, so it can't be sent or sold.",
    points: [
      "Claim missions once every 30 days for 200 Stardust.",
      "A PvE win pays 4 to 30 Stardust, depending on the enemy. You can earn at most 100 a month this way.",
      "Only the main banner accepts Stardust, at 10 Stardust per summon.",
      "A hero summoned with Stardust is soulbound. It can battle, ascend and fuse, but you can never list it on the market.",
    ],
    facts: [["Missions", "200 / 30 days"], ["PvE cap", "100 / 30 days"], ["Per summon", "10 Stardust"]],
  },
  {
    id: "collection", title: "Collection, ascension and fusing", kicker: "Collection", art: "ascension.png",
    alt: "One small monster shown at three growing stages on stone pedestals",
    lead: "Summoning a hero you already own gives you a duplicate. A duplicate is worth burning.",
    points: [
      "Ascend. Burn a duplicate to raise your main copy by one constellation level, from C1 up to C6. Each level adds a small bonus, and C6 adds about 15% power at most.",
      "Fuse. Burn a duplicate for shards instead, 9 for a 3-star, 28 for a 4-star and 280 for a 5-star. Shards buy cosmetics.",
      "Loaners. Your three starter heroes can battle and rank, but can't be listed, ascended, fused or wagered.",
    ],
    facts: [["Constellations", "C1 to C6"], ["Fuse 3 / 4 / 5 star", "9 / 28 / 280"], ["Loaners", "battle only"]],
  },
  {
    id: "battles", title: "3v3 battles", kicker: "Arena", art: "arena.png",
    alt: "Two teams of three pixel monsters facing each other across a gothic arena",
    lead: "A match is three heroes against three heroes, played turn by turn on chain.",
    points: [
      "Bring 3 to 6 heroes. Then draft. Pick 3 in order, add a reserve if you brought more than 3, and ban 1 of your opponent's heroes. A banned hero on their team is replaced by their reserve.",
      "Team cost is at most 7. A 3-star costs 1, a 4-star costs 2 and a 5-star costs 3. Each hero may appear once, and the reserve can't be rarer than your weakest pick.",
      "A match lasts up to 60 turns. If both teams are still standing, the side with more heroes left wins, then the side with more total HP.",
      "Direct matches can stake MONO. Ranked matches never do. PvE fights against enemies are free and pay Stardust.",
    ],
    facts: [["Bring", "3 to 6"], ["Team cost cap", "7"], ["Max length", "60 turns"]],
  },
  {
    id: "elements", title: "The element chart", kicker: "Elements", art: null,
    alt: "",
    lead: "Every hero has one of six elements. Attacks deal more or less damage depending on the defender's element.",
    points: [
      "Super effective deals x1.5 damage. Resisted deals x0.75. Everything else is x1.",
      "Water beats Fire, Fire beats Wind, Wind beats Earth, and Earth beats Water. Each of those matchups is resisted the other way round.",
      "Light and Shadow both hit each other for x1.5, and nothing resists it.",
      "The chart changes direct damage only. Burn and other damage over time ignore elements.",
    ],
    facts: [["Super effective", "x1.5"], ["Resisted", "x0.75"], ["Elements", "6"]],
    diagram: "elements",
  },
  {
    id: "lockin", title: "Lock in, switching and timeouts", kicker: "Commit and reveal", art: null,
    alt: "",
    lead: "Both players choose at the same time, so nobody can react to the other's move.",
    points: [
      "Lock in sends only a hash of your move and a secret salt. Your opponent can't read it or copy it, and it only works for this match, round and side.",
      "Once both sides have locked in, the app sends your reveal for you. The reveal that completes the pair resolves the turn in the same transaction.",
      "Switching is a move. It goes before attacks, so the incoming hero takes the hit. A switch clears buffs and shields, but the hero keeps its HP, energy, cooldown and burn.",
      "Timeouts. You get 25 slots to lock in, plus a time bank of 750 slots, and 75 slots to reveal. A slot is about 0.4 seconds. Anyone can claim a timeout, and the side that missed its window loses.",
    ],
    facts: [["Lock in window", "25 slots + bank"], ["Reveal window", "75 slots"], ["Time bank", "750 slots"]],
    diagram: "lockin",
  },
  {
    id: "ranked", title: "Ranked: tiers, Elo and season rewards", kicker: "Ranked", art: "ranks.png",
    alt: "A stone staircase of six steps climbing toward a golden crown",
    lead: "Ranked matches have no stake. You queue with heroes you own, and the program pairs you with a player near your rating.",
    points: [
      "Rating starts at 1,000 and moves by integer Elo. It is zero-sum, so what one player gains the other loses. K is 40 for your first 10 games and 20 after that.",
      "A rematch against anyone from your last 32 games rates at K 0, so farming one friend gains nothing. Your shown tier rises at once and only drops once you are 25 points under its line.",
      "When a season ends, the top 10 split the season vault. Ranks 1 to 10 take 15%, 10%, 7%, 5%, 4%, 3%, 2.5%, 1.5%, 1% and 1% of it.",
      "The vault is fed by the 5% market fee and 40% of every match rake.",
    ],
    facts: [["Start rating", "1,000"], ["K factor", "40, then 20"], ["Paid out", "top 10"]],
    diagram: "tiers",
  },
  {
    id: "market", title: "Market", kicker: "Market", art: "market.png",
    alt: "A gothic merchant stall with a lantern, a pile of gold coins and a treasure chest",
    lead: "Players trade heroes with each other, and the price is always in MONO.",
    points: [
      "List a hero you summoned with MONO for any price in MONO. USDC is never accepted.",
      "When someone buys it, 5% of the price goes to the season vault and the seller gets the rest. The hero moves to the buyer in one transaction.",
      "A listed hero can't fight. Cancel the listing to take it back.",
      "Loaners and Stardust heroes can't be listed.",
    ],
    facts: [["Currency", "MONO only"], ["Fee", "5% to the vault"], ["Not for sale", "loaners, soulbound"]],
  },
  {
    id: "lore", title: "Lore: Orisond", kicker: "The world", art: null,
    alt: "",
    lead: "In Orisond every sound began with one toll. The Unhanded Bell hangs in the Tollhallow, the cathedral at the heart of candlelit Candlemark, and no living hand has ever rung it. Each stroke shakes loose the echo of a soul, and the Glaziers set those echoes in stained glass. A pane is cut once, and when a window runs dark its heroes are gone for good. You are a Caller: you bring burned coin to the Altar of Answering, take a soul that answers to you alone, then seal your vow in wax and fight in the Undercroft.",
    points: [
      "Bellwrights keep the Belfry Ledger. No hand may touch the Bell.",
      "Glaziers' Covenant cut the windows and never recut a pane.",
      "Waxen Exchequer strikes the monos and owns Lantern Row.",
      "Ashen Choir runs the sealed rites of the Undercroft.",
      "Lantern Pilgrims walk the Murk and call with grace, not coin. The Hollow Court, below it all, wants to muffle the Bell.",
      "Season I, The Ashen Crown: the ember in the Choir's Crown has gone out and a smear of violet-black wax sits on its rim. Four windows, four Patrons, one missing flame. Every seal broken this season adds ash to the Crown.",
    ],
    facts: [["World", "Orisond"], ["City", "Candlemark"], ["Season I", "The Ashen Crown"]],
  },
  {
    id: "fairness", title: "Randomness and fairness", kicker: "Fair play", art: "fairness.png",
    alt: "A golden hourglass beside a chain of stone blocks and a sealed scroll",
    lead: "Summons use the SlotHashes sysvar. There is no oracle that can go offline or be bribed.",
    points: [
      "A summon fixes a target slot 8 slots ahead. The reveal reads that slot's hash and mixes it with the summon's own key.",
      "Anyone can send the reveal. The cards always go to the player who summoned, so a helper can't take or re-roll them.",
      "Only one summon can be in flight per banner, so you can't sample outcomes and retry.",
      "If the target slot was skipped, anyone can re-roll it to a fresh slot. If nobody reveals within 512 slots, anyone can forfeit it and the MONO stays burned.",
      "A slot leader could still bias a summon by skipping a block, at the cost of that block's rewards. That is acceptable on devnet. A VRF oracle is planned before any mainnet launch.",
    ],
    facts: [["Target slot", "+8 slots"], ["Forfeit after", "512 slots"], ["Who reveals", "anyone"]],
  },
];

export type CodexId = (typeof CODEX)[number]["id"];

export type Tip = { title: string; text: string; page: string; target: readonly string[] };

/** One tip per screen. `target` lists CSS selectors, tried in order, for the control the tip points at. */
export const TIPS: Record<ScreenName, Tip> = {
  Summon: {
    title: "Your first summon",
    text: "Summon here once you are registered and hold MONO. One summon costs 10 MONO, and the Pity meter below shows how close you are to a guaranteed 5-star at summon 90.",
    page: "summon", target: ["main .sm-pull", "main .sm-cta button"],
  },
  Collection: {
    title: "Your heroes",
    text: "Burn a duplicate under Ascension to raise a hero up to C6, or list one on the Marketplace for MONO. Loaners can't be traded.",
    page: "collection", target: ["main .tcg", "main [data-hero]"],
  },
  Arena: {
    title: "Fight for Stardust",
    text: "Pick a fighter, then beat an Enemy. PvE fights are free and pay Stardust, which buys summons on the main banner.",
    page: "stardust", target: ["main .gx-btn.ghost.sm", "main .gx-panel"],
  },
  Match: {
    title: "3v3 matches",
    text: "Bring 3 to 6 heroes, then draft 3 picks, 1 reserve and 1 ban. Lock in hides your move until both sides have chosen.",
    page: "battles", target: ["main .mt-pick", "main .gx-panel"],
  },
  Ranked: {
    title: "Climb the ladder",
    text: "Join the queue with 3 to 6 heroes to play a rated match. Your rating starts at 1,000 and the top 10 share the season vault.",
    page: "ranked", target: ["main .gx-panel button", "main .gx-panel"],
  },
  Shop: {
    title: "Cosmetics",
    text: "Spend MONO (burned) or shards from fusing duplicates on card frames and name titles. What you equip is remembered in this browser only.",
    page: "collection", target: ["main .cs-item button", "main .gx-panel"],
  },
  Wallet: {
    title: "Fund your wallet",
    text: "Airdrop SOL for fees, add test USDC, then buy MONO in the shop. Register first to get three free loaner heroes.",
    page: "start", target: ["main .panel button", "main .gx-panel button"],
  },
};

/** The Codex page that explains each screen, for the help menu. */
export const PAGE_FOR_SCREEN: Record<ScreenName, string> = {
  Summon: "summon", Collection: "collection", Arena: "battles", Match: "battles", Ranked: "ranked", Shop: "collection", Wallet: "start",
};
