import type { ReactNode } from "react";
import sprites from "./sprites.json";
import { TIERS, short, type Character, type Stats } from "./chain";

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

// Art is cosmetic and off-chain: a character's PDA picks one of its tier's monsters, so every client shows the same one.
const MONSTERS = [
  ["emberkit", "mossling", "puddlepup"],
  ["frostfang", "thornback", "voltwing"],
  ["shadeweaver", "arcowl", "magmaroc"],
  ["aurelion", "nyxdrake", "pyrephoenix"],
];
const ENEMY_ART = ["enemy-slime", "enemy-foxspirit", "enemy-golem", "enemy-wyrm"];
const title = (id: string) => id[0].toUpperCase() + id.slice(1);
const monsterOf = (c: Pick<Character, "pk" | "tier">) => MONSTERS[c.tier][c.pk.toBytes()[0] % MONSTERS[c.tier].length];
export const monsterName = (c: Pick<Character, "pk" | "tier">) => title(monsterOf(c));

const Art = ({ id, size, tier }: { id: string; size: number; tier: number }) => (
  <img className="art" src={`/monsters/${id}.png`} width={size} height={size} alt="" style={{ filter: `drop-shadow(0 0 ${size / 12}px ${TIER_COLOR[tier]}88)` }} />
);
export const CharSprite = ({ c, size = 48 }: { c: Pick<Character, "pk" | "tier">; size?: number }) => <Art id={monsterOf(c)} size={size} tier={c.tier} />;
export const EnemySprite = ({ id, tier, size = 48 }: { id: number; tier: number; size?: number }) =>
  ENEMY_ART[id] ? <Art id={ENEMY_ART[id]} size={size} tier={tier} /> : <Sprite name="golem" size={size} color={TIER_COLOR[tier]} />;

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
        <CharSprite c={c} size={56} />
        <div>
          <div><b>{monsterName(c)}</b></div>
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
