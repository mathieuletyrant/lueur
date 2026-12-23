import { useCallback, useEffect, useRef, useState } from "react";

export type Look = {
  brightness: number;
  saturation: number;
  min_brightness: number;
  smoothing_ms: number;
  cut_fade_ms: number;
  offset_ms: number;
  spread: number;
  fit_area: boolean;
  centered_smoothing: boolean;
  auto_exposure: boolean;
  warm_greys: number;
  flash_guard: number;
  black_threshold: number;
  black_falloff: number;
};

export type SyncConfig = { learn_report_delay: boolean; jump_ms: number; drift_ms: number };

export type Library = { name: string; jellyfin: string; path: string };

export type Corner = "bottom-left" | "top-left" | "top-right" | "bottom-right";

export type WledConfig = {
  host: string;
  start: Corner;
  clockwise: boolean;
  left: number;
  top: number;
  right: number;
  bottom: number;
  gamma: number;
};

export type WledFound = { host: string; name: string; version: string; leds: number };

/** A TV: its device, the Area around it and its own Look. */
export type Room = { name: string; device?: string | null; area?: string | null; look: Look };

export type Config = {
  store: string;
  hue: { bridge: string; area?: string | null };
  wled: WledConfig;
  jellyfin: { url: string; device?: string | null };
  libraries: Library[];
  look: Look;
  /** By id; kept but unused while `rooms_on` is off. */
  rooms: Record<string, Room>;
  rooms_on: boolean;
  /** Who gets the lights when several rooms play; `order` lists room ids, highest first.
   *  One keeps them `keep_seconds` after its film ends, for the next episode. */
  turns: { mode: "first" | "priority"; order: string[]; keep_seconds: number };
  auto_analyze: boolean;
  lights_on: boolean;
  auto_scan_minutes: number;
  exclude: string[];
  sync: SyncConfig;
  analysis: { max_speed: number; window: { start: number; end: number } | null };
  jobs: number;
  paired: boolean;
  has_api_key: boolean;
};

export type LiveChannel = { id: number; x: number; y: number; z: number; color: [number, number, number] };

export type RoomStatus = { id: string; area: string | null; channels: LiveChannel[]; playing: string | null; error: string | null };

export type Status = {
  player: {
    error: string | null;
    jellyfin_error: string | null;
    /** The room whose lights are in use; `area` and `channels` are its own. */
    room: string | null;
    area: string | null;
    streaming: boolean;
    channels: LiveChannel[];
    rooms: RoomStatus[];
    playing: {
      title: string;
      path: string | null;
      device: string;
      position: number;
      duration: number | null;
      paused: boolean;
      has_track: boolean;
      report_delay: number | null;
      exposure: number | null;
    } | null;
  };
  queue: {
    jobs: number;
    running: { name: string; progress: number | null; cpu: boolean }[];
    pending: number;
    next: string[];
    done: number;
    failed: { name: string; error: string }[];
    waiting_for_window: boolean;
  };
  last_scan: LastScan | null;
  hold: { path: string; t: number } | null;
};

export type LastScan = { at: number; auto: boolean; queued: number; removed: number };

export type Bridge = { ip: string; id: string | null; name: string | null; model: string | null };
export type Area = {
  id: string;
  metadata: { name: string };
  channels: { channel_id: number; position: { x: number; y: number; z: number } }[];
  status: string;
  configuration_type: string;
};
export type JellyfinLibrary = { name: string; kind: string; locations: string[] };
export type LibraryStats = Library & { exists: boolean; videos: number; analyzed: number };
export type Video = {
  library: string;
  name: string;
  folder: string;
  path: string;
  analyzed: boolean;
  duration: number | null;
  state: "running" | "queued" | null;
};
export type Dir = { path: string; parent: string | null; dirs: string[] };

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const r = await fetch(`/api/${path}`, {
    method,
    headers: body === undefined ? undefined : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const data = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(data.error ?? `${r.status} ${r.statusText}`);
  return data as T;
}

export const api = {
  config: () => call<Config>("GET", "config"),
  patch: (p: unknown) => call<Config>("PATCH", "config", p),
  status: () => call<Status>("GET", "status"),
  bridges: () => call<Bridge[]>("GET", "bridges"),
  pair: (host: string) => call<{ paired: boolean }>("POST", "bridge/pair", { host }),
  areas: () => call<Area[]>("GET", "areas"),
  wledDiscover: () => call<WledFound[]>("GET", "wled/discover"),
  wledInfo: (host: string) => call<WledFound>("GET", `wled/info?host=${encodeURIComponent(host)}`),
  test: (room: string, channel?: number) => call<object>("POST", "test", { room, channel }),
  jellyfinInfo: () => call<{ name: string; version: string }>("GET", "jellyfin/info"),
  jellyfinDevices: () => call<string[]>("GET", "jellyfin/devices"),
  jellyfinLibraries: () => call<JellyfinLibrary[]>("GET", "jellyfin/libraries"),
  libraries: () => call<LibraryStats[]>("GET", "libraries"),
  scan: () => call<LastScan>("POST", "scan"),
  stop: () => call<object>("POST", "scan/stop"),
  videos: () => call<Video[]>("GET", "videos"),
  frameUrl: (path: string, t: number, width = 960) =>
    `/api/frame?path=${encodeURIComponent(path)}&t=${t.toFixed(1)}&w=${width}`,
  // The duration is in the URL so a new analysis isn't served from the browser cache.
  barcode: (path: string, duration: number) =>
    call<string[]>("GET", `barcode?path=${encodeURIComponent(path)}&d=${duration.toFixed(0)}`),
  giveLights: (room: string) => call<object>("PUT", "lights", { room }),
  hold: (room: string, path: string, t: number) => call<object>("PUT", "hold", { room, path, t }),
  unhold: () => call<object>("DELETE", "hold"),
  analyze: (path: string) => call<{ queued: boolean }>("POST", "analyze", { path }),
  fs: (path: string) => call<Dir>("GET", `fs?path=${encodeURIComponent(path)}`),
};

/** Loads once (and on `reload()`), keeping the last good value on errors. */
export function useLoad<T>(fn: () => Promise<T>, deps: unknown[] = []) {
  const [data, setData] = useState<T>();
  const [error, setError] = useState<string>();
  const [loading, setLoading] = useState(true);
  const reload = useCallback(() => {
    setLoading(true);
    fn()
      .then((d) => {
        setData(d);
        setError(undefined);
      })
      .catch((e: Error) => setError(e.message))
      .finally(() => setLoading(false));
  }, deps);
  useEffect(reload, [reload]);
  return { data, error, loading, reload, setData };
}

/** Polls `fn` every `ms` while the tab is visible. */
export function usePoll<T>(fn: () => Promise<T>, ms: number) {
  const [data, setData] = useState<T>();
  const fnRef = useRef(fn);
  fnRef.current = fn;
  useEffect(() => {
    let alive = true;
    let timer: number;
    const tick = async () => {
      if (!document.hidden) {
        try {
          const d = await fnRef.current();
          // The same answer keeps the same object: nothing renders again while nothing changes.
          if (alive) setData((prev) => (JSON.stringify(prev) === JSON.stringify(d) ? prev : d));
        } catch {
          // The next poll tries again.
        }
      }
      if (alive) timer = window.setTimeout(tick, ms);
    };
    tick();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [ms]);
  return { data };
}

/** Calls `fn` once input settles for `ms`: one request per slider pause, not per pixel. */
export function useDebounced<A extends unknown[]>(fn: (...a: A) => void, ms = 150) {
  const timer = useRef<number>(undefined);
  const fnRef = useRef(fn);
  fnRef.current = fn;
  useEffect(() => () => clearTimeout(timer.current), []);
  return useCallback((...a: A) => {
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => fnRef.current(...a), ms);
  }, [ms]);
}
