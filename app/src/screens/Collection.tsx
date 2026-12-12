import { useState } from "react";
import { useApp, NeedWallet } from "../App";
import { buy, cancelListing, fuse, list } from "../actions";
import { ascend } from "../arena3";
import { HeroArt, HeroCard } from "../HeroCard";
import { describeBonus, heroMeta, rarityClass } from "../heroes";
import { ElementSigil, MonoIcon } from "../ui";
import { bannerOf, program, who, type Character, type Snapshot } from "../v4";
import { explorerAddress } from "../chain";
import "./shop.css";
import "./market.css";

function ListControl({ c }: { c: Character }) {
  const { w, busy, run } = useApp();
  const [price, setPrice] = useState(10);
  if (c.inBattle) return null;
  if (c.loaner) return <div className="mk-loaner" title="Starter copies can battle, but never be listed, wagered or ascended">Loaner · not tradable</div>;
  if (c.soulbound) return <div className="mk-loaner" title="Summoned with Stardust: it can battle, ascend and fuse, but never be listed">Soulbound · not tradable</div>;
  if (c.listed) return <button className="gx-btn danger sm" disabled={busy} onClick={() => run("Cancel listing", () => cancelListing(w!, c))}>Cancel listing</button>;
  return (
    <div className="mk-list">
      <div className="mk-field">
        <input className="num" type="number" min={0.01} step={0.01} value={price} onChange={(e) => setPrice(Number(e.target.value))} aria-label="Price in MONO" /><span>MONO</span>
      </div>
      <button className="gx-btn ghost sm" disabled={busy || price <= 0} onClick={() => run("List", () => list(w!, c, price))}>List</button>
    </div>
  );
}

const FILTERS = ["All", "5★", "4★", "3★", "Listed", "Loaners"] as const;
type Filter = (typeof FILTERS)[number];
const keep = (snap: Snapshot, f: Filter) => (c: Character) =>
  f === "All" || (f === "Loaners" ? c.loaner : f === "Listed" ? c.listed : `${snap.heroes.get(c.heroId)?.stars}★` === f);
const byRank = (snap: Snapshot) => (a: Character, b: Character) =>
  (snap.heroes.get(b.heroId)?.stars ?? 0) - (snap.heroes.get(a.heroId)?.stars ?? 0) || a.heroId - b.heroId || a.serial - b.serial;

/** One row per owned hero: constellation level, its six bonuses, and a button that burns a duplicate into the best copy. */
function Ascension({ snap }: { snap: Snapshot }) {
  const { w, busy, run } = useApp();
  const owned = new Map<number, Character[]>();
  for (const c of snap.mine) if (!c.loaner) owned.set(c.heroId, [...(owned.get(c.heroId) ?? []), c]);
  const rows = [...owned.entries()].sort(([a], [b]) => (snap.heroes.get(b)?.stars ?? 0) - (snap.heroes.get(a)?.stars ?? 0) || a - b);
  return (
    <section className="gx-panel panel" data-ascension>
      <div className="gx-head"><h2>Ascension</h2><span className="rule" /><span className="meta">burn a duplicate to raise a constellation, or fuse it for shards · <b className="num" data-shards={snap.player?.shards ?? 0}>{snap.player?.shards ?? 0}</b> shards · <a href="#Shop">spend them in the Shop</a></span></div>
      {rows.length ? rows.map(([heroId, copies]) => {
        const hero = snap.heroes.get(heroId);
        if (!hero) return null;
        const usable = copies.filter((c) => !c.listed && !c.inBattle).sort((x, y) => y.constellation - x.constellation || x.serial - y.serial);
        const main = usable[0];
        const dup = usable.slice(1).sort((x, y) => x.constellation - y.constellation)[0];
        const level = Math.max(...copies.map((c) => c.constellation));
        const slot = dup && bannerOf(snap, dup)?.slots.find((x) => x.heroId === heroId);
        const noMint = !!slot && slot.burned >= slot.minted;
        const shards = snap.config?.fuseReward[hero.stars - 3] ?? 0;
        return (
          <div className={`asc-row ${rarityClass(hero.stars)}`} key={heroId} data-asc-hero={heroId} data-level={level}>
            <HeroArt id={heroId} size={56} stars={hero.stars} />
            <div className="asc-main">
              <div><ElementSigil element={hero.element} size={16} /> <b>{heroMeta(heroId).name}</b> <span className="dim num">{copies.length} cop{copies.length === 1 ? "y" : "ies"}</span></div>
              <div className="asc-pips" aria-label={`Constellation ${level}`}>{hero.constellations.map((_, i) => <i key={i} className={i < level ? "on" : ""} />)}<b className="num">C{level}</b></div>
              <ul className="asc-bonus">{hero.constellations.map((b, i) => <li key={i} className={i < level ? "on" : ""}><span className="num">C{i + 1}</span> {describeBonus(b)}</li>)}</ul>
            </div>
            <div className="asc-acts">
              <button className="gx-btn ghost sm" disabled={busy || !main || !dup || level >= 6 || main.constellation >= 6 || noMint} title={noMint ? "The banner has no minted copy of this hero left to burn" : !dup ? "You need a second copy to burn" : level >= 6 ? "Already at C6" : `Burn copy #${dup.serial}`}
                onClick={() => run(`Ascend ${heroMeta(heroId).name.split(" ")[0]}`, () => ascend(w!, main, dup))}>{level >= 6 ? "Max C6" : dup ? `Ascend to C${main.constellation + 1}` : "Need a duplicate"}</button>
              {dup && <button className="gx-btn ghost sm" disabled={busy || noMint} title={`Burn copy #${dup.serial} for ${shards} shards, spent in the Shop`}
                onClick={() => run(`Fuse ${heroMeta(heroId).name.split(" ")[0]}`, () => fuse(w!, main, dup))}>Fuse for {shards} shards</button>}
            </div>
          </div>
        );
      }) : <div className="gx-empty">Summon heroes first. Duplicates of one hero can be burned to ascend it.</div>}
    </section>
  );
}

/** How a player proves a hero is theirs without trusting this app. */
function Verify({ owner }: { owner: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <section className="gx-panel panel" data-verify-block>
      <div className="gx-head"><h2>Verify ownership</h2><span className="rule" /><span className="meta">no need to trust this page</span></div>
      <div className="dim">
        Each hero is an account owned by the Monomons program <a className="num" href={explorerAddress(program.programId)} target="_blank" rel="noreferrer">{program.programId.toBase58()}</a>.
        It stores its owner (your wallet), hero id, serial and constellation. Its owner changes only through a market buy. Use Verify on-chain on any card to read the account yourself, or <a href={`#Verify/${owner}`} data-verify-wallet>verify your whole wallet</a>.
      </div>
      <div className="vf-addr"><span className="dim">Your wallet</span><span className="num">{owner}</span>
        <button className="gx-btn ghost sm" onClick={async () => { await navigator.clipboard.writeText(owner); setCopied(true); setTimeout(() => setCopied(false), 1500); }}>{copied ? "Copied" : "Copy"}</button></div>
    </section>
  );
}

export default function CollectionScreen() {
  const { w, snap, busy, run } = useApp();
  const [filter, setFilter] = useState<Filter>("All");
  if (!snap) return <div className="gx-empty">Loading…</div>;
  const supply = (c: Character) => bannerOf(snap, c)?.slots.find((s) => s.heroId === c.heroId)?.supply;
  const card = (c: Character, tray: React.ReactNode, theirs = false) => {
    const hero = snap.heroes.get(c.heroId);
    return hero ? <HeroCard key={c.pk.toBase58()} hero={hero} c={c} supply={supply(c)} frame={theirs ? null : undefined}>{tray}</HeroCard> : null;
  };
  const mine = [...snap.mine].sort(byRank(snap));
  const shown = mine.filter(keep(snap, filter));
  const others = snap.listings.filter((l) => !w || !l.seller.equals(w.publicKey));
  const fee = snap.config ? snap.config.resaleFeeBps / 100 : 0;

  return (
    <div className="gx mk">
      {w && <Ascension snap={snap} />}
      <section className="gx-panel panel">
        <div className="gx-head">
          <h2>Your heroes</h2>
          <div className="mk-tabs" role="group" aria-label="Filter by rarity">
            {FILTERS.map((f) => <button key={f} className="mk-tab" aria-pressed={filter === f} onClick={() => setFilter(f)}>{f}</button>)}
          </div>
          <span className="rule" />
          <span className="meta">{shown.length} of {mine.length} heroes</span>
        </div>
        {!w ? <NeedWallet /> : mine.length ? (
          shown.length ? (
            <div className="mk-grid">{shown.map((c) => card(c, <div className="mk-tray"><ListControl c={c} /></div>))}</div>
          ) : <div className="gx-empty">No {filter} heroes.</div>
        ) : <div className="gx-empty">No heroes yet. Head to Summon to call your first.</div>}
      </section>
      <section className="gx-panel panel">
        <div className="gx-head"><h2>Marketplace</h2><span className="rule" /><span className="meta">{fee}% fee, paid in MONO</span></div>
        {others.length ? (
          <div className="mk-grid">
            {others.map((l) => {
              const dear = snap.mono < l.price;
              return card(l.character, (
                <div className="mk-tray">
                  <div className="mk-price"><b><MonoIcon /> {l.price.toFixed(2)}</b><span>MONO · by <span className="num">{who(snap, l.seller)}</span></span></div>
                  {w && <button className="gx-btn" disabled={busy || dear} onClick={() => run("Buy", () => buy(w, l))}>{dear ? "Not enough MONO" : "Buy"}</button>}
                </div>
              ), true);
            })}
          </div>
        ) : <div className="gx-empty">Nothing listed by other players.</div>}
      </section>
      {w && mine.length > 0 && <Verify owner={w.publicKey.toBase58()} />}
    </div>
  );
}
