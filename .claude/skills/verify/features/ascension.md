# Collection: ascension and loaners

## Sub-features
- Ascension panel (top of Collection): one row per owned hero with its constellation level C0 to C6, six pips, the six bonuses (lit up to the level), and **Ascend to C(n+1)**, which burns a duplicate copy into the best copy (`ascend`). Disabled with "Need a duplicate" or "Max C6".
- Cards carry a **C n** tag after ascending, an element sigil by the name and a **Loaner** badge on the three free starter copies, which show "Loaner · not tradable" instead of a list control.

## Driving it with Playwright
`[data-asc-hero="<id>"][data-level]`, button `Ascend to C1`; `.tcg-tag.loan`; filter **Loaners**. The journey summons ×10 first, because a duplicate can only be burned while the banner slot has `minted > burned`, which preloaded fixture heroes (Brannoc) do not; it then ascends the first row whose button is enabled. Proof: `14-summon-x10.png`, `15-ascension-before.png`, `16-ascension-after.png`.

## Fuse

Each ascension row with a second copy has **Fuse for N shards** (N is `config.fuse_reward` by rarity: 9 / 28 / 280). It burns the duplicate; the header's `[data-shards]` count rises by N and the hero's card count drops by one.
