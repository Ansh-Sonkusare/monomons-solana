import { useCallback, useEffect, useState } from "react";
import type { ScreenName } from "./content";

const KEY = "monomons-onboarding-v1";
const SCREENS: readonly ScreenName[] = ["Summon", "Collection", "Arena", "Match", "Ranked", "Wallet"];
const isScreen = (x: unknown): x is ScreenName => SCREENS.some((s) => s === x);

/** What this browser remembers. The checklist's ticks are never stored, they come from chain state. */
export type Progress = {
  /** The welcome screen was answered (started or skipped). Until then a new visitor sees it. */
  welcomed: boolean;
  /** The "Your first steps" panel is expanded. */
  coachOpen: boolean;
  /** The panel was closed with its x. */
  coachHidden: boolean;
  /** Screens whose one-time tip was dismissed. */
  tips: readonly ScreenName[];
};
const FRESH: Progress = { welcomed: false, coachOpen: true, coachHidden: false, tips: [] };

/** Parses localStorage at the boundary, so a hand-edited or older value falls back to a fresh start. */
function parse(raw: string | null): Progress {
  try {
    const v: unknown = JSON.parse(raw ?? "null");
    if (typeof v !== "object" || v === null) return FRESH;
    const o: Record<string, unknown> = { ...v };
    return {
      welcomed: o.welcomed === true,
      coachOpen: o.coachOpen !== false,
      coachHidden: o.coachHidden === true,
      tips: Array.isArray(o.tips) ? o.tips.filter(isScreen) : [],
    };
  } catch { return FRESH; }
}

export function useProgress() {
  const [p, setP] = useState<Progress>(() => parse(localStorage.getItem(KEY)));
  useEffect(() => { localStorage.setItem(KEY, JSON.stringify(p)); }, [p]);
  const update = useCallback((patch: Partial<Progress>) => setP((cur) => ({ ...cur, ...patch })), []);
  const dismissTip = useCallback((s: ScreenName) => setP((cur) => (cur.tips.includes(s) ? cur : { ...cur, tips: [...cur.tips, s] })), []);
  return { p, update, dismissTip };
}
