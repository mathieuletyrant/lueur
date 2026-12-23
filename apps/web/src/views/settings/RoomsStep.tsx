import { ChevronDown, ChevronUp, Plus, Trash2 } from "lucide-react";
import { useState } from "react";
import { api, type Config, type Room, useLoad } from "../../api";
import { roomIds, useApp } from "../../context";
import { Alert, Button, Field, Input, Segmented, Select } from "../../ui";
import { Step } from "./Step";

/** From one TV to several: what is set today becomes the first room, the next one starts from its Look. */
export function firstRooms(cfg: Config, area?: string | null): Record<string, Room> {
  return {
    1: { name: area ?? "Room 1", device: cfg.jellyfin.device, area: cfg.hue.area, look: cfg.look },
    2: { name: "Room 2", look: { ...cfg.look, offset_ms: 0 } },
  };
}

/** Several TVs: which device plays in which entertainment area. */
export function RoomsStep({ done, locked }: { done: boolean; locked: boolean }) {
  const { cfg, status, patch } = useApp();
  const [open, setOpen] = useState(true);
  const [error, setError] = useState<string>();
  const areas = useLoad(() => (cfg.paired ? api.areas() : Promise.resolve([])), [cfg.paired, cfg.hue.bridge]);
  const devices = useLoad(() => (cfg.has_api_key ? api.jellyfinDevices() : Promise.resolve([])), [cfg.has_api_key, cfg.jellyfin.url]);
  const ids = roomIds(cfg);
  const rooms = ids.map((id) => [id, cfg.rooms[id]] as const);
  const byPriority = cfg.turns.mode === "priority";

  const send = (p: unknown) =>
    patch(p).then(() => setError(undefined), (e: Error) => setError(e.message));
  const save = (p: Record<string, unknown>) => send({ rooms: p });
  /** Swaps a room with the one above it. */
  const raise = (i: number) => {
    const order = [...ids];
    [order[i - 1], order[i]] = [order[i], order[i - 1]];
    send({ turns: { order } });
  };
  const add = () => {
    const id = Math.max(0, ...rooms.map(([id]) => Number(id) || 0)) + 1;
    save({ [id]: { name: `Room ${id}`, look: { ...rooms[0][1].look, offset_ms: 0 } } });
  };
  const remove = (id: string, name: string) => {
    if (confirm(`Remove ${name || `Room ${id}`}, with its look and sync offset?`)) save({ [id]: null });
  };

  return (
    <Step
      n={2}
      title="Rooms"
      done={done}
      locked={locked}
      open={open}
      onToggle={() => setOpen(!open)}
      summary={rooms.map(([id, r]) => r.name || `Room ${id}`).join(", ")}
    >
      <p className="mb-4 text-sm text-zinc-500">
        Each room ties a Jellyfin device to the entertainment area around it. The bridge drives one area at a time, so
        rooms take turns.
      </p>
      {(error ?? areas.error) && <div className="mb-4"><Alert>{error ?? areas.error}</Alert></div>}
      <ul className="space-y-3">
        {rooms.map(([id, r], i) => {
          const area = areas.data?.find((a) => a.id === r.area || a.metadata.name === r.area);
          const problem = status?.player.rooms.find((s) => s.id === id)?.error;
          return (
            <li key={id} className="rounded-xl border border-white/[0.08] bg-white/[0.02] p-4">
              <div className="grid items-end gap-4 sm:grid-cols-[1fr_1fr_1fr_auto]">
                <Field label="Name">
                  <Input
                    defaultValue={r.name}
                    onBlur={(e) => e.target.value.trim() !== r.name && save({ [id]: { name: e.target.value.trim() } })}
                    onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
                  />
                </Field>
                <Field label="Jellyfin device">
                  <Select value={r.device ?? ""} onChange={(e) => save({ [id]: { device: e.target.value || null } })}>
                    <option value="">Any other device</option>
                    {[...new Set([...(devices.data ?? []), ...(r.device ? [r.device] : [])])].map((d) => (
                      <option key={d} value={d}>{d}</option>
                    ))}
                  </Select>
                </Field>
                <Field label="Entertainment area">
                  <Select value={area?.id ?? r.area ?? ""} onChange={(e) => save({ [id]: { area: e.target.value || null } })}>
                    <option value="">Pick an area</option>
                    {r.area && !area && <option value={r.area}>{areas.data ? "Not found" : "…"}</option>}
                    {areas.data?.map((a) => (
                      <option key={a.id} value={a.id}>{a.metadata.name}</option>
                    ))}
                  </Select>
                </Field>
                <div className="flex">
                  {byPriority && (
                    <>
                      <Button variant="ghost" className="px-2" disabled={i === 0} onClick={() => raise(i)} aria-label={`Move ${r.name} up`} icon={<ChevronUp className="size-4" />} />
                      <Button variant="ghost" className="px-2" disabled={i === rooms.length - 1} onClick={() => raise(i + 1)} aria-label={`Move ${r.name} down`} icon={<ChevronDown className="size-4" />} />
                    </>
                  )}
                  <Button variant="ghost" className="px-2" onClick={() => remove(id, r.name)} aria-label={`Remove ${r.name}`} icon={<Trash2 className="size-4" />} />
                </div>
              </div>
              {problem && <p className="mt-3 text-xs text-amber-200/90">{problem}</p>}
            </li>
          );
        })}
      </ul>
      <div className="mt-4 flex flex-wrap items-center gap-3">
        <Button onClick={add} icon={<Plus className="size-4" />}>Add a room</Button>
        <span className="text-xs text-zinc-500">Look and Sync offset are set per room, on their pages.</span>
      </div>
      {rooms.length > 1 && (
        <div className="mt-5 border-t border-white/[0.06] pt-5">
          <p className="mb-2 text-sm font-medium">When several rooms play</p>
          <div className="max-w-xs">
            <Segmented
              label="When several rooms play"
              value={cfg.turns.mode}
              onChange={(mode) => send({ turns: { mode } })}
              options={[
                { value: "first", label: "First to play" },
                { value: "priority", label: "By priority" },
              ]}
            />
          </div>
          <p className="mt-2 text-xs text-zinc-500">
            {byPriority
              ? "The highest room in the list gets the lights, even in the middle of another room's film."
              : "The room that started first keeps the lights until it stops."}
            {" "}A room paused for 30 seconds lets another one take them.
          </p>
          <p className="mt-5 mb-2 text-sm font-medium">Between episodes</p>
          <div className="max-w-xs">
            <Segmented
              label="Between episodes"
              value={cfg.turns.keep_seconds}
              onChange={(keep_seconds) => send({ turns: { keep_seconds } })}
              options={[
                { value: 0, label: "Off" },
                { value: 30, label: "30 s" },
                { value: 60, label: "1 min" },
                { value: 120, label: "2 min" },
                { value: 300, label: "5 min" },
              ]}
            />
          </div>
          <p className="mt-2 text-xs text-zinc-500">
            How long a room that stops keeps the lights from the others, so its next episode still has them.
          </p>
        </div>
      )}
    </Step>
  );
}
