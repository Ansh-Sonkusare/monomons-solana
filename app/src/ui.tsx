import type { ReactNode } from "react";
import sprites from "./sprites.json";
import { SPRITE_OF, TIERS, short, type Character, type Stats } from "./chain";

export const TIER_COLOR = ["#9fb4b8", "#5aa9ff", "#b98cff", "#ffc857"];
type SpriteName = keyof typeof sprites;

export function Sprite({ name, size = 48, color }: { name: SpriteName; size?: number; color: string }) {
  const p = sprites[name];
  return (
    <svg width={size} height={size} viewBox="0 0 12 12" shapeRendering="crispEdges" aria-hidden="true">
      <path d={p.b} fill={color} />
      <path d={p.s} fill="#000" fillOpacity={0.3} />
      <path d={p.w} fill="#fff" fillOpacity={0.8} />
      <path d={p.e} fill="#071116" />
    </svg>
  );
}

export const CharSprite = ({ tier, size }: { tier: number; size?: number }) => <Sprite name={SPRITE_OF[tier]} size={size} color={TIER_COLOR[tier]} />;

export function StatGrid({ stats }: { stats: Stats }) {
  return (
    <div className="stats">
      {(["hp", "atk", "def", "spd"] as const).map((k) => (
        <div key={k}><span className="dim">{k.toUpperCase()}</span><span className="num">{stats[k]}</span></div>
      ))}
    </div>
  );
}

export function CharCard({ c, children, selected, onSelect }: { c: Character; children?: ReactNode; selected?: boolean; onSelect?: () => void }) {
  return (
    <div className={`card${selected ? " sel" : ""}`} onClick={onSelect} style={onSelect ? { cursor: "pointer" } : undefined}>
      <div className="card-top">
        <CharSprite tier={c.tier} />
        <div>
          <div className={`tier t${c.tier}`}>{TIERS[c.tier]}</div>
          <div className="num dim" style={{ fontSize: 12 }}>{short(c.pk)}</div>
          <div className="row" style={{ marginTop: 4 }}>
            {c.listed && <span className="tag">Listed</span>}
            {c.inBattle && <span className="tag">In battle</span>}
          </div>
        </div>
      </div>
      <StatGrid stats={c.stats} />
      {children}
    </div>
  );
}

export function Bar({ value, max, color }: { value: number; max: number; color: string }) {
  return <div className="bar"><div style={{ width: `${Math.max(0, Math.min(100, (value / max) * 100))}%`, background: color }} /></div>;
}

export function Panel({ title, right, children }: { title: string; right?: ReactNode; children: ReactNode }) {
  return (
    <section className="panel">
      <div className="panel-head"><h2>{title}</h2>{right}</div>
      {children}
    </section>
  );
}
