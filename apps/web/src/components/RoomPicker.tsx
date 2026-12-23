import { roomIds, useApp } from "../context";
import { Segmented } from "../ui";

/** Which room the page shows and tunes; nothing with a single TV. */
export function RoomPicker() {
  const { cfg, room, setRoom } = useApp();
  const ids = roomIds(cfg);
  if (ids.length < 2) return null;
  return (
    <Segmented
      label="Room"
      value={room}
      onChange={setRoom}
      options={ids.map((id) => ({ value: id, label: cfg.rooms[id].name || `Room ${id}` }))}
    />
  );
}
