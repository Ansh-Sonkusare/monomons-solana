# Collection: ascension and loaners

## Sub-features
- Ascension panel (top of Collection): one row per owned hero with its constellation level C0 to C6, six pips, the six bonuses (lit up to the level), and **Ascend to C(n+1)**, which burns a duplicate copy into the best copy (`ascend`). Disabled with "Need a duplicate" or "Max C6".
- Cards carry a **C n** tag after ascending, an element sigil by the name and a **Loaner** badge on the three free starter copies, which show "Loaner · not tradable" instead of a list control.

## Driving it with Playwright
`[data-asc-hero="<id>"][data-level]`, button `Ascend to C1`; `.tcg-tag.loan`; filter **Loaners**. Demo owns two Brannoc (201), so the journey ascends it and then expects one card and level 1. Proof: `14-ascension-before.png`, `15-ascension-after.png`.
