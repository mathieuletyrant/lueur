import { Clapperboard, Library, Settings2, SlidersHorizontal } from "lucide-react";
import { createContext, useContext } from "react";
import { type Access, type Config, type Status, type User } from "./api";

export type Ctx = {
  cfg: Config;
  patch: (p: unknown) => Promise<Config>;
  reloadConfig: () => void;
  status?: Status;
  access: Access;
  user: User | null;
  /** After signing in or out. */
  reloadUser: () => void;
  go: (v: View) => void;
};

export const AppCtx = createContext<Ctx>(null!);

export const useApp = () => useContext(AppCtx);

export const views = {
  now: { label: "Now", icon: Clapperboard },
  library: { label: "Library", icon: Library },
  look: { label: "Look", icon: SlidersHorizontal },
  setup: { label: "Settings", icon: Settings2 },
} as const;

export type View = keyof typeof views;

/** The pages this access opens. */
export const viewsFor = (access: Access) =>
  (Object.keys(views) as View[]).filter((v) => access !== "restricted" || v === "now" || v === "look");

/** Setup steps done, in onboarding order. */
export function setupSteps(cfg: Config, status?: Status) {
  return {
    bridge: cfg.paired,
    // A WLED Strip has no Area to pick: its controller is enough.
    area: cfg.paired && !!(cfg.wled.host || cfg.hue.area || status?.player.area),
    jellyfin: !!cfg.jellyfin.url && cfg.has_api_key,
    libraries: cfg.libraries.length > 0,
  };
}
