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

/** What the signed-in user may do; everyone is an admin without a sign-in. */
export type Access = "admin" | "full" | "restricted";
export type User = { id: string; name: string; admin: boolean };
/** No access: sign in first. */
export type Who = { access: Access | null; user: User | null };

export type Config = {
  store: string;
  hue: { bridge: string; area?: string | null };
  wled: WledConfig;
  jellyfin: { url: string; device?: string | null };
  login: { enabled: boolean; users: "none" | "restricted" | "full" };
  libraries: Library[];
  look: Look;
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

export type Status = {
  player: {
    error: string | null;
    jellyfin_error: string | null;
    area: string | null;
    streaming: boolean;
    channels: LiveChannel[];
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

/** Sent on `window` when the server asks to sign in (again). */
export const SIGNED_OUT = "lueur:signed-out";

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const r = await fetch(`/api/${path}`, {
    method,
    headers: body === undefined ? undefined : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const data = await r.json().catch(() => ({}));
  if (r.status === 401 && path !== "login") dispatchEvent(new Event(SIGNED_OUT));
  if (!r.ok) throw new Error(data.error ?? `${r.status} ${r.statusText}`);
  return data as T;
}

export const api = {
  who: () => call<Who>("GET", "login"),
  login: (name: string, password: string) => call<User>("POST", "login", { name, password }),
  logout: () => call<object>("DELETE", "login"),
  config: () => call<Config>("GET", "config"),
  patch: (p: unknown) => call<Config>("PATCH", "config", p),
  status: () => call<Status>("GET", "status"),
  bridges: () => call<Bridge[]>("GET", "bridges"),
  pair: (host: string) => call<{ paired: boolean }>("POST", "bridge/pair", { host }),
  areas: () => call<Area[]>("GET", "areas"),
  wledDiscover: () => call<WledFound[]>("GET", "wled/discover"),
  wledInfo: (host: string) => call<WledFound>("GET", `wled/info?host=${encodeURIComponent(host)}`),
  test: (channel?: number) => call<object>("POST", "test", { channel }),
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
  hold: (path: string, t: number) => call<object>("PUT", "hold", { path, t }),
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
