import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import { HeroCard, Star } from "../HeroCard";
import { cap, heroMeta, rarityClass } from "../heroes";
import { LORE } from "../lore";
import { ElementSigil } from "../ui";
import type { Hero } from "../v4";
import "./calling.css";

/** The result of a confirmed reveal. The overlay only stages it; it never decides anything. */
export type Called = { heroes: number[]; serials: number[]; soulbound: boolean };
export type CallingProps = {
  result: Called;
  heroes: Map<number, Hero>;
  /** Hero ids the player already owned (and could ascend) before this summon. */
  owned: Set<number>;
  /** Pity after the summon, for the summary line. */
  pity: { five: number; hardFive: number; four: number; hardFour: number } | null;
  /** "Summon again" is hidden when null; `reason` replaces its label when it can't run. */
  again: { label: string; reason: string | null } | null;
  onAgain: () => void;
  onClose: () => void;
};

type Phase = { k: "intro" } | { k: "hero"; i: number } | { k: "sum" };
type Pull = { id: number; serial: number; hero: Hero; dup: boolean };

const FOCUSABLE = "button:not([disabled])";
// ponytail: the intro timers mirror the CSS timelines in calling.css; change both together.
const INTRO_MS = { 3: 2900, 4: 2900, 5: 5000 } as const;
const BELL = [[7, 2], [6, 4], [5, 6], [4, 8], [4, 8], [4, 8], [3, 10], [3, 10], [3, 10], [2, 12], [2, 12], [1, 14], [1, 14], [0, 16], [0, 16], [6, 4]];
const bellPath = BELL.map(([x, w], y) => `M${x} ${y}h${w}v1h-${w}z`).join("");
const WEDGES = 16;
const pt = (a: number) => `${(50 + 50 * Math.sin(a)).toFixed(2)}% ${(50 - 50 * Math.cos(a)).toFixed(2)}%`;

export default function Calling({ result, heroes, owned, pity, again, onAgain, onClose }: CallingProps) {
  const reduced = useMemo(() => matchMedia("(prefers-reduced-motion: reduce)").matches, []);
  // Lowest rarity first so a 4★ or 5★ is always among the last reveals.
  const pulls = useMemo(() => {
    const seen = new Set(owned);
    const all = result.heroes.map((id, i) => ({ id, serial: result.serials[i], hero: heroes.get(id) })).filter((p): p is Omit<Pull, "dup"> => !!p.hero);
    all.sort((a, b) => a.hero.stars - b.hero.stars);
    return all.map((p): Pull => { const dup = seen.has(p.id); seen.add(p.id); return { ...p, dup }; });
  }, [result, heroes, owned]);
  const best = Math.max(3, ...pulls.map((p) => p.hero.stars)) as 3 | 4 | 5;
  const [phase, setPhase] = useState<Phase>(reduced ? { k: "sum" } : { k: "intro" });
  const box = useRef<HTMLDivElement>(null);

  // Cover the app: inert root, no first-steps dock, focus returns to the opener on close.
  useEffect(() => {
    const opener = document.activeElement;
    const root = document.getElementById("root");
    if (root) root.inert = true;
    document.body.classList.add("calling-open");
    box.current?.focus();
    return () => {
      if (root) root.inert = false;
      document.body.classList.remove("calling-open");
      if (opener instanceof HTMLElement) opener.focus();
    };
  }, []);

  const first = (): Phase => (pulls.length ? { k: "hero", i: 0 } : { k: "sum" });
  useEffect(() => {
    if (phase.k !== "intro") return;
    const t = setTimeout(() => setPhase(first()), INTRO_MS[best]);
    return () => clearTimeout(t);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [phase.k]);

  const advance = () => setPhase((p) => (p.k === "intro" ? first() : p.k === "hero" ? (p.i + 1 < pulls.length ? { k: "hero", i: p.i + 1 } : { k: "sum" }) : p));
  const skip = () => setPhase({ k: "sum" });

  const keydown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") { e.stopPropagation(); phase.k === "sum" ? onClose() : skip(); return; }
    if (e.key === "Tab" && box.current) {
      const items = [...box.current.querySelectorAll<HTMLElement>(FOCUSABLE)];
      if (!items.length) { e.preventDefault(); return; }
      const f = items[0], l = items[items.length - 1];
      if (e.shiftKey && (document.activeElement === f || document.activeElement === box.current)) { e.preventDefault(); l.focus(); }
      else if (!e.shiftKey && document.activeElement === l) { e.preventDefault(); f.focus(); }
      return;
    }
    if (phase.k !== "sum" && (e.key === " " || e.key === "Enter" || e.key === "ArrowRight") && !(e.target instanceof HTMLButtonElement)) { e.preventDefault(); advance(); }
  };

  const hi = pulls.filter((p) => p.hero.stars >= 4);
  return createPortal(
    <div ref={box} className={`calling ${rarityClass(best)}${reduced ? " reduced" : ""}`} role="dialog" aria-modal="true" aria-label="The Calling" tabIndex={-1} onKeyDown={keydown}>
      <div className="c-vignette" aria-hidden="true" />
      {phase.k !== "sum" && <button className="gx-btn ghost sm c-skip" onClick={skip}>Skip</button>}
      {phase.k === "intro" && <Intro best={best} onSpeed={advance} />}
      {phase.k === "hero" && <Reveal key={phase.i} p={pulls[phase.i]} n={phase.i + 1} total={pulls.length} soulbound={result.soulbound} last={phase.i + 1 === pulls.length} onNext={advance} />}
      {phase.k === "sum" && (
        <div className="c-sum" data-summary>
          <h2 className="c-title">{pulls.length === 1 ? "The Calling is answered" : "The Calling is answered ×" + pulls.length}</h2>
          {hi.length > 0 && <div className="c-sub">{hi.length === 1 ? "A bright pane was set" : `${hi.length} bright panes were set`}</div>}
          <div className={`c-grid n${pulls.length}`}>
            {[...pulls].reverse().map((p, i) => (
              <div key={i} className={`c-cell ${rarityClass(p.hero.stars)}${p.hero.stars >= 4 ? " bright" : ""}`} style={{ "--i": i } as CSSProperties} data-stars={p.hero.stars}>
                <HeroCard hero={p.hero} c={{ serial: p.serial, listed: false, inBattle: false, soulbound: result.soulbound }} art={pulls.length === 1 ? 170 : 84} kit={false} />
                {p.dup ? <span className="c-chip dup">Ascension +1</span> : <span className="c-chip new">New</span>}
              </div>
            ))}
          </div>
          {pity && <div className="c-pity" data-pity>Pity: 5★ <b className="num">{pity.five} / {pity.hardFive}</b> · 4★ <b className="num">{pity.four} / {pity.hardFour}</b></div>}
          <div className="c-actions">
            {again && <button className="gx-btn" disabled={!!again.reason} onClick={onAgain}>{again.reason ?? again.label}</button>}
            <button className="gx-btn ghost" data-autofocus onClick={onClose}>Close</button>
          </div>
        </div>
      )}
    </div>,
    document.body,
  );
}

/** Bell toll, light gathering in a rose window, then a beam in the colour of the best pane. Gold breaks the window. */
function Intro({ best, onSpeed }: { best: 3 | 4 | 5; onSpeed: () => void }) {
  return (
    <div className="c-intro" onClick={onSpeed} aria-label="Click to speed up">
      <div className="c-ring" /><div className="c-ring b" />
      <svg className="c-bell" viewBox="0 0 16 16" shapeRendering="crispEdges" aria-hidden="true"><path d={bellPath} fill="#b9975a" /></svg>
      <div className="c-window" aria-hidden="true">
        <div className="c-pane">
          <div className="c-leads" /><div className="c-core" />
        </div>
        {best === 5 && Array.from({ length: WEDGES }, (_, i) => {
          const a0 = (i / WEDGES) * Math.PI * 2, a1 = ((i + 1) / WEDGES) * Math.PI * 2, m = (a0 + a1) / 2;
          const d = 26 + ((i * 53) % 30);
          return <div key={i} className="c-pane shard" style={{ clipPath: `polygon(50% 50%, ${pt(a0)}, ${pt(a1)})`, "--dx": `${(Math.sin(m) * d).toFixed(0)}vmin`, "--dy": `${(-Math.cos(m) * d * 0.7).toFixed(0)}vmin`, "--r": `${((i % 2 ? 1 : -1) * (40 + (i * 29) % 80))}deg` } as CSSProperties}><div className="c-leads" /><div className="c-core" /></div>;
        })}
      </div>
      <div className="c-beam" aria-hidden="true" />
      <div className="c-flash" aria-hidden="true" />
      <div className="c-hint">Click to speed up</div>
    </div>
  );
}

const PARTICLES = Array.from({ length: 18 }, (_, i) => ({ a: (i / 18) * 360 + (i % 3) * 7, d: 150 + ((i * 47) % 110), s: 4 + (i % 3) * 2 }));

function Reveal({ p, n, total, soulbound, last, onNext }: { p: Pull; n: number; total: number; soulbound: boolean; last: boolean; onNext: () => void }) {
  const { hero } = p, meta = heroMeta(p.id), voice = LORE[p.id]?.voice;
  return (
    <div className={`c-stage ${rarityClass(hero.stars)} s${hero.stars}`} onClick={onNext} data-stars={hero.stars} data-reveal={n}>
      <div className="c-aura" aria-hidden="true" />
      {hero.stars === 5 && <><div className="c-rays" aria-hidden="true" /><div className="c-halo" aria-hidden="true" /><div className="c-wash" aria-hidden="true" /></>}
      {hero.stars >= 4 && (
        <div className="c-burst" aria-hidden="true">
          {PARTICLES.map((q, i) => <i key={i} style={{ "--a": `${q.a}deg`, "--d": `${q.d}px`, "--s": `${q.s}px` } as CSSProperties} />)}
        </div>
      )}
      <img className="c-art" src={`/${meta.art}.png`} alt={meta.name} style={{ imageRendering: "pixelated" }} />
      <div className="c-info">
        <div className="c-stars" role="img" aria-label={`${hero.stars} star`}>{Array.from({ length: hero.stars }, (_, i) => <span key={i} style={{ "--k": i } as CSSProperties}><Star size={22} /></span>)}</div>
        <h2 className="c-name">{meta.name}</h2>
        <div className="c-elem"><ElementSigil element={hero.element} size={24} /><span>{meta.role} · {cap(hero.element)}</span></div>
        {voice && <q className="c-voice">{voice}</q>}
        <div className="c-tags">
          {p.dup ? <span className="c-chip dup">Duplicate · Ascension +1</span> : <span className="c-chip new">New</span>}
          {soulbound && <span className="c-chip soul">Soulbound</span>}
        </div>
      </div>
      <button className="gx-btn c-next" onClick={(e) => { e.stopPropagation(); onNext(); }}>{last ? "Summary" : "Next"}<small className="num">{n} / {total}</small></button>
    </div>
  );
}

/** Dev only (`?calling=demo|3|4|5`, `&n=1` for a single): a fixed result for every rarity treatment. Callers guard it with import.meta.env.DEV so production builds drop it. */
export function demoCalling() {
  const q = new URLSearchParams(location.search), tier = q.get("calling");
  if (!tier) return null;
  const pools = { 3: [301, 302, 303, 304, 305, 306, 301, 302, 303, 304], 4: [301, 302, 303, 304, 305, 306, 302, 303, 304, 201], 5: [301, 302, 303, 304, 305, 306, 202, 201, 102, 101] } as const;
  let heroes: number[] = [...pools[tier === "3" ? 3 : tier === "4" ? 4 : 5]];
  if (q.get("n") === "1") heroes = [heroes[heroes.length - 1]];
  return { r: { heroes, serials: heroes.map((_, i) => 100 + i), soulbound: q.get("soul") === "1" } as Called, count: (heroes.length === 1 ? 1 : 10) as 1 | 10, pay: "mono" as const, owned: new Set([301, 102]) };
}
