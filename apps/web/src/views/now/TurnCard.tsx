import { Lightbulb } from "lucide-react";
import { useState } from "react";
import { api } from "../../api";
import { useApp } from "../../context";
import { Alert, Button, Card, Pill } from "../../ui";

/** A room plays without the lights: who has them, and a button to give them to another. */
export function TurnCard() {
  const { cfg, status, setRoom } = useApp();
  const [asked, setAsked] = useState<string>();
  const [error, setError] = useState<string>();
  const playing = (status?.player.rooms ?? []).filter((r) => r.playing && cfg.rooms[r.id]);
  const holder = status?.player.room;
  if (playing.every((r) => r.id === holder)) return null;
  // The one with the lights stopped, and keeps them for its next episode.
  const waiting = !!holder && !playing.some((r) => r.id === holder);

  const give = async (id: string) => {
    setAsked(id);
    setError(undefined);
    try {
      await api.giveLights(id);
      setRoom(id);
      // The player sees it at Jellyfin's next report, a second at most.
      await new Promise((r) => setTimeout(r, 1500));
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setAsked(undefined);
    }
  };

  return (
    <Card className="px-5 py-4">
      <p className="text-sm font-medium">
        {waiting ? `${cfg.rooms[holder]?.name || `Room ${holder}`} keeps the lights for its next episode` : "Several rooms are playing"}
      </p>
      <ul className="mt-2 divide-y divide-white/[0.05]">
        {playing.map((r) => (
          <li key={r.id} className="flex min-h-13 items-center justify-between gap-4 py-2">
            <div className="min-w-0">
              <p className="text-sm">{cfg.rooms[r.id].name || `Room ${r.id}`}</p>
              <p className="truncate text-xs text-zinc-500">{r.playing}</p>
            </div>
            {r.id === holder ? (
              <Pill tone="green">Has the lights</Pill>
            ) : (
              <Button onClick={() => give(r.id)} loading={asked === r.id} disabled={!!asked} icon={<Lightbulb className="size-4" />}>
                Give it the lights
              </Button>
            )}
          </li>
        ))}
      </ul>
      <p className="mt-1 text-xs text-zinc-500">A room you give the lights to keeps them until it stops.</p>
      {error && <div className="mt-3"><Alert>{error}</Alert></div>}
    </Card>
  );
}
