import type { ReactNode } from "react";
import sprites from "./sprites.json";

export { short } from "./chain";
/** Frame glow per star count: 3★ blue, 4★ violet, 5★ gold. */
export const TIER_COLOR = ["#5aa9ff", "#b98cff", "#ffc857"];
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

/** The MONO coin, shown by every MONO amount. */
export const MonoIcon = ({ size = 16 }: { size?: number }) => <img className="mono-ico" src="/ui/mono.png" width={size} height={size} alt="" />;

/** The six element sigils, one per on-chain element. */
export const ElementSigil = ({ element, size = 20 }: { element: string; size?: number }) => <img className="elem-ico" src={`/elements/${element}.png`} width={size} height={size} alt={element} title={element[0].toUpperCase() + element.slice(1)} />;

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
