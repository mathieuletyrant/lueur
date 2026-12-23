import { Clapperboard, Library, Settings2, SlidersHorizontal } from "lucide-react";
import { createContext, useContext } from "react";
import { type Config, type Look, type RoomStatus, type Status } from "./api";

export type Ctx = {
  cfg: Config;
  patch: (p: unknown) => Promise<Config>;
  reloadConfig: () => void;
  status?: Status;
  /** The room the pages show and tune, by id ("" with a single TV). */
  room: string;
  setRoom: (id: string) => void;
  /** Its Look, and how to change it. */
  look: Look;
  patchLook: (p: Partial<Look>) => Promise<Config>;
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

/** The rooms in use, highest priority first: none with a single TV, or with a WLED Strip. */
export function roomIds(cfg: Config) {
  const rank = (id: string) => (cfg.turns.order.includes(id) ? cfg.turns.order.indexOf(id) : Infinity);
  // The ids missing from the order come last, and Infinity - Infinity is NaN: compare, don't subtract.
  return cfg.wled.host || !cfg.rooms_on ? [] : Object.keys(cfg.rooms).sort((a, b) => (rank(a) === rank(b) ? 0 : rank(a) < rank(b) ? -1 : 1));
}

/** A room's lights, with their colors when they are the ones in use. */
export function roomLights(room: string, status?: Status): Pick<RoomStatus, "area" | "channels"> & { streaming: boolean } {
  const p = status?.player;
  if (p && p.room === room) return p;
  const r = p?.rooms.find((r) => r.id === room);
  return { area: r?.area ?? null, channels: r?.channels ?? [], streaming: false };
}

/** Setup steps done, in onboarding order. */
export function setupSteps(cfg: Config, status?: Status) {
  return {
    bridge: cfg.paired,
    // A WLED Strip has no Area to pick: its controller is enough.
    area: cfg.paired && !!(cfg.wled.host || cfg.hue.area || roomIds(cfg).length || status?.player.area),
    jellyfin: !!cfg.jellyfin.url && cfg.has_api_key,
    libraries: cfg.libraries.length > 0,
  };
}
