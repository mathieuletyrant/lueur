import { useState } from "react";
import { roomIds, setupSteps, useApp } from "../../context";
import { PageHeader, Segmented } from "../../ui";
import { AnalysisSettings } from "./AnalysisSettings";
import { AreaStep } from "./AreaStep";
import { BridgeStep } from "./BridgeStep";
import { JellyfinStep } from "./JellyfinStep";
import { LibrariesStep } from "./LibrariesStep";
import { firstRooms, RoomsStep } from "./RoomsStep";
import { WledStep } from "./WledStep";

type Lights = "hue" | "wled";

export function SettingsView() {
  const { cfg, status, patch } = useApp();
  const s = setupSteps(cfg, status);
  const [lights, setLights] = useState<Lights>(cfg.wled.host ? "wled" : "hue");

  // Back to Hue: the Strip's Layout stays saved, only its controller is forgotten.
  const choose = (next: Lights) => {
    setLights(next);
    if (next === "hue" && cfg.wled.host) patch({ wled: { host: "" } });
  };

  // Each way keeps its own settings, to switch back and forth.
  const several = roomIds(cfg).length > 0;
  const setSeveral = (on: boolean) => {
    const rooms = on && !Object.keys(cfg.rooms).length ? firstRooms(cfg, status?.player.area) : undefined;
    patch({ rooms_on: on, rooms });
  };

  return (
    <div>
      <PageHeader
        title="Settings"
        subtitle="Connect your lights and Jellyfin, tell lueur where your films are, and how to analyze them."
      />
      <div className="mb-4 flex flex-wrap items-center gap-3">
        <span className="text-sm text-zinc-400">Lights</span>
        <div className="w-72">
          <Segmented
            label="Lights"
            value={lights}
            onChange={choose}
            options={[
              { value: "hue", label: "Philips Hue" },
              { value: "wled", label: "WLED strip" },
            ]}
          />
        </div>
        {lights === "hue" && s.bridge && (
          <>
            <span className="text-sm text-zinc-400 sm:ml-4">TVs</span>
            <div className="w-72">
              <Segmented
                label="TVs"
                value={several ? "several" : "one"}
                onChange={(v) => setSeveral(v === "several")}
                options={[
                  { value: "one", label: "One TV" },
                  { value: "several", label: "Several rooms" },
                ]}
              />
            </div>
          </>
        )}
      </div>
      <ol className="space-y-4">
        {lights === "wled" ? (
          <WledStep done={!!cfg.wled.host} />
        ) : (
          <>
            <BridgeStep done={s.bridge} />
            {roomIds(cfg).length ? (
              <RoomsStep done={s.area} locked={!s.bridge} />
            ) : (
              <AreaStep done={s.area} locked={!s.bridge} />
            )}
          </>
        )}
        <JellyfinStep n={lights === "wled" ? 2 : 3} done={s.jellyfin} />
        <LibrariesStep n={lights === "wled" ? 3 : 4} done={s.libraries} locked={!s.jellyfin} />
      </ol>
      <div className="mt-8">
        <AnalysisSettings />
      </div>
    </div>
  );
}
