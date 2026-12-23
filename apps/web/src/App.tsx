import { Loader2 } from "lucide-react";
import { useEffect, useState } from "react";
import { api, SIGNED_OUT, useLoad, usePoll, type Who } from "./api";
import { BottomTabs } from "./components/layout/BottomTabs";
import { TopBar } from "./components/layout/TopBar";
import { AppCtx, type Ctx, setupSteps, type View, views, viewsFor } from "./context";
import { Alert } from "./ui";
import { LibraryView } from "./views/library";
import { LoginView } from "./views/login";
import { LookView } from "./views/look";
import { NowView } from "./views/now";
import { SettingsView } from "./views/settings";

const fromHash = (): View => {
  const h = location.hash.slice(2);
  return h in views ? (h as View) : "now";
};

/** Asks to sign in when the server does, then shows the app. */
export default function App() {
  const who = useLoad(api.who);
  useEffect(() => {
    addEventListener(SIGNED_OUT, who.reload);
    return () => removeEventListener(SIGNED_OUT, who.reload);
  }, [who.reload]);

  if (!who.data) return <Waiting error={who.error} />;
  if (!who.data.access) return <LoginView onDone={who.reload} />;
  // Another user starts afresh: nothing of the one before stays on the page.
  return <Main key={who.data.user?.id} access={who.data.access} user={who.data.user} reloadUser={who.reload} />;
}

function Waiting({ error }: { error?: string }) {
  return (
    <div className="grid min-h-dvh place-items-center p-4">
      {error ? <Alert>lueur is unreachable: {error}</Alert> : <Loader2 className="size-5 animate-spin text-zinc-500" />}
    </div>
  );
}

function Main({ access, user, reloadUser }: { access: NonNullable<Who["access"]>; user: Who["user"]; reloadUser: () => void }) {
  const [asked, setView] = useState<View>(fromHash);
  const view = viewsFor(access).includes(asked) ? asked : "now";
  const config = useLoad(api.config);
  const { data: status } = usePoll(api.status, view === "now" ? 400 : 1500);

  useEffect(() => {
    const on = () => setView(fromHash());
    addEventListener("hashchange", on);
    return () => removeEventListener("hashchange", on);
  }, []);

  const go = (v: View) => {
    location.hash = `/${v}`;
    scrollTo({ top: 0 });
  };

  if (!config.data) return <Waiting error={config.error} />;

  const cfg = config.data;
  const steps = Object.values(setupSteps(cfg, status));
  const ctx: Ctx = {
    cfg,
    status,
    access,
    user,
    reloadUser,
    go,
    reloadConfig: config.reload,
    patch: async (p) => {
      const c = await api.patch(p);
      config.setData(c);
      return c;
    },
  };
  // Not for a restricted user to finish.
  const setupDone = access === "restricted" || steps.every(Boolean);

  return (
    <AppCtx.Provider value={ctx}>
      <div className="pt-safe min-h-dvh">
        <TopBar view={view} setupDone={setupDone} player={status?.player} />
        <main className="mx-auto w-full max-w-5xl px-4 pt-6 pb-28 md:px-6 md:pt-10 md:pb-12">
          {view === "now" && <NowView />}
          {view === "library" && <LibraryView />}
          {view === "look" && <LookView />}
          {view === "setup" && <SettingsView />}
        </main>
      </div>

      <BottomTabs view={view} setupDone={setupDone} />
    </AppCtx.Provider>
  );
}
