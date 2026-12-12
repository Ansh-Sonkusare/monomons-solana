import { useEffect, useState } from "react";
import { useApp, NeedWallet } from "../App";
import { claimMissions, pull, reveal, type Currency, type PullResult } from "../actions";
import { HeroCard } from "../HeroCard";
import { artUrl, cap, heroMeta, rarityClass } from "../heroes";
import { MonoIcon, Sprite } from "../ui";
import { HARD_FOUR, SOFT_FOUR, nextRates, period, type Banner, type Pity, type Snapshot, type Summonable } from "../v4";
import "./summon.css";

// ~400 ms per slot; rough on purpose, players only need the order of magnitude.
const duration = (slots: number) => { const s = Math.round(slots * 0.4); return s < 60 ? `${s} s` : s < 3600 ? `${Math.round(s / 60)} min` : `${Math.round(s / 3600)} h`; };

function Meter({ label, n, soft, hard, note }: { label: string; n: number; soft: number; hard: number; note: string }) {
  return (
    <div className="sm-meter" data-meter={label}>
      <div className="line"><span>{label}</span><b className="num">{n} / {hard}</b></div>
      <div className="sm-bar"><div style={{ width: `${(n / hard) * 100}%` }} /><i style={{ left: `${(soft / hard) * 100}%` }} title={`Odds start rising at summon ${soft}`} /></div>
      <div className="note">{note}</div>
    </div>
  );
}

function PityPanel({ pity, banner, pending }: { pity: Pity | null; banner: Banner; pending: boolean }) {
  const r = nextRates(pity, banner.odds);
  const { soft5, hard5 } = banner.odds;
  const always = banner.odds.featuredBps >= 10_000;
  const feat = banner.featured !== null ? heroMeta(banner.featured).name : null;
  const sinceFive = pity?.sinceFive ?? 0, sinceFour = pity?.sinceFour ?? 0;
  const fiveLeft = banner.slots.filter((s) => s.stars === 5).reduce((n, s) => n + s.supply - s.minted, 0);
  return (
    <section className="gx-panel sm-pity">
      <div className="gx-head"><h2>Pity</h2><span className="rule" /><span className="meta">Your progress on this banner</span></div>
      <Meter label="5★" n={sinceFive} soft={soft5} hard={hard5} note={`5★ chance on your next summon: ${r.five.toFixed(1)}%. It rises from summon ${soft5} and is guaranteed by ${hard5}.`} />
      <Meter label="4★" n={sinceFour} soft={SOFT_FOUR} hard={HARD_FOUR} note={`4★ or better: ${r.fourUp.toFixed(1)}%. Every 10 summons include at least one.`} />
      {feat && always && <div className="sm-fifty on">Every 5★ on this banner is {feat}.</div>}
      {feat && !always && (
        <div className={`sm-fifty${pity?.guaranteed ? " on" : ""}`} data-guaranteed={!!pity?.guaranteed}>
          {pity?.guaranteed ? <><b>Guaranteed.</b> Your next 5★ will be {feat}.</> : <><b>50/50.</b> Your next 5★ has an even chance to be {feat}. If it isn't, the one after is guaranteed.</>}
        </div>
      )}
      {fiveLeft < 5 && <div className="sm-warn">Only {fiveLeft} 5★ cards left on this banner. Once they're gone, pity can't award a 5★.</div>}
      {pending && <div className="note">Pity updates once your pending summon is revealed.</div>}
    </section>
  );
}

function Reveal({ result, snap, onClose }: { result: PullResult; snap: Snapshot; onClose: () => void }) {
  const [shown, setShown] = useState(0);
  useEffect(() => {
    if (shown >= result.heroes.length) return;
    const t = setTimeout(() => setShown((n) => n + 1), shown === 0 ? 700 : 450);
    return () => clearTimeout(t);
  }, [shown, result.heroes.length]);
  const best = Math.max(...result.heroes.map((id) => snap.heroes.get(id)?.stars ?? 3));
  return (
    <div className={`sm-overlay r${best - 2}`} role="dialog" aria-label="Summon result">
      <div className="sm-burst" />
      <div className="sm-kicker">{result.heroes.length === 1 ? "You summoned" : `${result.heroes.length}-summon`}</div>
      <div className={`sm-results${result.heroes.length > 1 ? " multi" : ""}`}>
        {result.heroes.map((id, i) => {
          const hero = snap.heroes.get(id);
          return (
            <div key={i} className={`flip${i < shown ? " on" : ""} ${hero ? rarityClass(hero.stars) : ""}`} data-flipped={i < shown} onClick={() => setShown((n) => Math.max(n, i + 1))}>
              <div className="flip-in">
                <div className="face back"><Sprite name="mystery" size={72} color="#d8473b" /></div>
                <div className="face front">{hero && <HeroCard hero={hero} c={{ serial: result.serials[i], listed: false, inBattle: false, soulbound: result.soulbound }} art={result.heroes.length > 1 ? 96 : 150} kit={result.heroes.length === 1} />}</div>
              </div>
            </div>
          );
        })}
      </div>
      <div className="row">
        {shown < result.heroes.length && <button className="gx-btn ghost" onClick={() => setShown(result.heroes.length)}>Reveal all</button>}
        <button className="gx-btn" onClick={onClose}>Done</button>
      </div>
    </div>
  );
}

/** Stardust: the free soft currency. Missions pay it monthly, PvE wins pay it up to a cap, and the main banner takes it for summons. */
function StardustPanel({ snap }: { snap: Snapshot }) {
  const { w, busy, run } = useApp();
  const p = snap.player;
  if (!w || !p) return null;
  const claimed = p.missionsPeriod === period(Date.now() / 1000);
  return (
    <section className="gx-panel sm-dust" data-stardust={p.stardust}>
      <div className="gx-head"><h2>Stardust</h2><span className="rule" /><span className="meta">free, never tradable</span></div>
      <div className="row"><span className="sm-dust-bal">✧ <b className="num">{p.stardust.toFixed(0)}</b> Stardust</span>
        <button className="gx-btn ghost sm" disabled={busy || claimed} onClick={() => run("Claim missions", () => claimMissions(w))}>{claimed ? "Missions claimed this month" : "Claim missions"}</button>
      </div>
      <div className="note">Monthly missions pay 200. PvE wins pay more, up to {snap.config?.pveCap ?? 0} a month. Spend it on the main banner. Heroes summoned with Stardust are soulbound: they battle, ascend and fuse, but can't be listed.</div>
    </section>
  );
}

export default function SummonScreen() {
  const { w, snap } = useApp();
  const [which, setWhich] = useState(0);
  if (!snap) return <div className="gx-empty">Loading…</div>;
  const view = snap.banners[which] ?? snap.banners[0];
  if (!view) return <div className="gx-empty">No banner on this chain yet. Run scripts/localnet/seed-v4.mjs.</div>;
  const tabs = snap.banners.length > 1 && (
    <div className="mk-tabs sm-banners" role="group" aria-label="Banner">
      {snap.banners.map((b, i) => <button key={b.banner.id} className="mk-tab" aria-pressed={b === view} onClick={() => setWhich(i)}>{b.banner.acceptsSoft ? "Main banner" : "Premium banner"}</button>)}
    </div>
  );
  return <BannerView key={view.banner.id} view={view} snap={snap} tabs={tabs} dust={w && <StardustPanel snap={snap} />} />;
}

function BannerView({ view, snap, tabs, dust }: { view: Summonable; snap: Snapshot; tabs: React.ReactNode; dust: React.ReactNode }) {
  const { w, busy, run } = useApp();
  const [result, setResult] = useState<PullResult | null>(null);
  const { banner, pity, pending } = view;
  const stardust = snap.player?.stardust ?? 0;

  const left = (stars: number) => banner.slots.filter((s) => s.stars === stars).reduce((n, s) => n + s.supply - s.minted, 0);
  const total = (stars: number) => banner.slots.filter((s) => s.stars === stars).reduce((n, s) => n + s.supply, 0);
  const deckLeft = left(3) + left(4) + left(5) - banner.pending;
  const why = (count: number, pay: Currency) =>
    !snap.registered ? "Register to summon" : pending ? "Reveal your last summon" : (pay === "mono" ? snap.mono : stardust) < banner.price * count ? (pay === "mono" ? "Not enough MONO" : "Not enough Stardust") : deckLeft < count ? "Not enough cards left" : null;
  const go = (count: 1 | 10, pay: Currency) => async () => {
    const r = await run(`Summon ×${count}${pay === "stardust" ? " with Stardust" : ""}`, (stage) => pull(w!, banner.id, count, pay, stage));
    if (r) setResult(r);
  };
  const waited = pending ? snap.slot - pending.pulledSlot : 0;
  const feat = banner.featured !== null ? snap.heroes.get(banner.featured) : undefined;

  return (
    <div className="gx summon">
      <div className="sm-left">
        {tabs}
        <section className="gx-panel sm-splash">
          <div className="sm-rays" />
          {banner.featured !== null && <img className="sm-feat-art" src={artUrl(banner.featured)} alt="" style={{ imageRendering: "pixelated" }} />}
          <div className="sm-title">
            <div className="sm-kicker">{banner.acceptsSoft ? "Limited banner" : `Premium · ${(banner.odds.base5Bps / 100).toFixed(1)}% 5★`}</div>
            <h1 className="serif">{banner.featured !== null ? heroMeta(banner.featured).name : "Standard banner"}</h1>
            {feat && (banner.odds.featuredBps >= 10_000
              ? <p>{heroMeta(feat.id).role} · {cap(feat.element)}. Every 5★ is {heroMeta(feat.id).name.split(" ")[0]}. MONO only.</p>
              : <p>{heroMeta(feat.id).role} · {cap(feat.element)}. Every 5★ has a 50% chance to be {heroMeta(feat.id).name.split(" ")[0]}. Miss once and the next 5★ is guaranteed.</p>)}
          </div>
          <div className="sm-cta">
            <span className="sm-price"><MonoIcon /><b>{banner.price}</b> MONO per summon</span>
            {!w ? <NeedWallet /> : pending ? null : (
              <>
                <div className="row">
                  {([1, 10] as const).map((n) => {
                    const block = why(n, "mono");
                    return <button key={n} className={`gx-btn sm-pull${n === 10 ? "" : " ghost"}`} disabled={busy || !!block} onClick={go(n, "mono")} aria-label={block ?? `Summon ×${n} for ${banner.price * n} MONO`}>{block ?? <>Summon ×{n}<small>{banner.price * n} MONO</small></>}</button>;
                  })}
                </div>
                {banner.acceptsSoft && (
                  <div className="row">
                    {([1, 10] as const).map((n) => {
                      const block = why(n, "stardust");
                      return <button key={n} className="gx-btn ghost sm sm-dust-pull" disabled={busy || !!block} onClick={go(n, "stardust")} aria-label={block ? `${block} for ×${n}` : `Summon ×${n} for ${banner.price * n} Stardust`}>{block && n === 1 ? block : <>✧ ×{n} for {banner.price * n} Stardust</>}</button>;
                    })}
                  </div>
                )}
              </>
            )}
          </div>
          {w && pending && (
            <div className="sm-pending" data-pending>
              <b>Your summon ×{pending.count} is waiting for randomness.</b> Waiting for {duration(waited)}.
              <div className="row">
                <button className="gx-btn sm" disabled={busy} onClick={async () => { const r = await run("Reveal", (stage) => reveal(w, pending.pull, stage)); if (r) setResult(r); }}>Reveal</button>
              </div>
            </div>
          )}
        </section>
        {w && <PityPanel pity={pity} banner={banner} pending={!!pending} />}
        {dust}
      </div>
      <section className="gx-panel">
        <div className="gx-head"><h2>Banner stock</h2><span className="rule" /><span className="meta">{deckLeft} of {total(3) + total(4) + total(5)} cards left{banner.pending ? ` · ${banner.pending} reserved` : ""}</span></div>
        {([5, 4, 3] as const).map((stars) => (
          <div key={stars} className={`sm-tier ${rarityClass(stars)}`} data-stars={stars}>
            <div className="sm-tier-head"><span className="tcg-gem" aria-hidden="true" /><b>{stars}★</b><span className="num">{left(stars)} / {total(stars)} left</span></div>
            <div className="sm-deck">
              {banner.slots.filter((s) => s.stars === stars).sort((a, b) => a.heroId - b.heroId).map((s) => (
                <div key={s.heroId} className={`sm-row${s.supply === s.minted ? " out" : ""}`} data-hero={s.heroId}>
                  <img src={artUrl(s.heroId)} alt="" style={{ imageRendering: "pixelated" }} />
                  <span className="sm-name">{heroMeta(s.heroId).name}{s.heroId === banner.featured && <b className="sm-feat">Featured</b>}</span>
                  <div className="sm-stock"><div style={{ width: `${((s.supply - s.minted) / s.supply) * 100}%` }} /></div>
                  <span className="num sm-count">{s.supply - s.minted === 0 ? "Sold out" : `${s.supply - s.minted} / ${s.supply}`}</span>
                </div>
              ))}
            </div>
          </div>
        ))}
      </section>
      {result && <Reveal result={result} snap={snap} onClose={() => setResult(null)} />}
    </div>
  );
}
