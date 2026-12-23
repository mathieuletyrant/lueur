import { useState } from "react";
import { type Config } from "../../api";
import { LoginForm } from "../../components/LoginForm";
import { useApp } from "../../context";
import { Alert, Card, CardHeader, Segmented, SwitchRow } from "../../ui";

const USERS: { value: Config["login"]["users"]; label: string; hint: string }[] = [
  { value: "none", label: "None", hint: "Only Jellyfin admins can sign in." },
  { value: "restricted", label: "Restricted", hint: "The Now and Look pages: they tune the lights and switch them on or off." },
  {
    value: "full",
    label: "Full",
    hint: "Everything, films hidden from them in Jellyfin included. Only this sign-in and Jellyfin's address and key stay with admins.",
  },
];

/** Whether lueur asks to sign in, and what users who aren't Jellyfin admins may do. */
export function LoginCard({ locked }: { locked: boolean }) {
  const { cfg, user, patch, reloadUser } = useApp();
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState<string>();
  const { enabled, users } = cfg.login;
  const save = (login: Partial<Config["login"]>) =>
    patch({ login }).then(
      () => {
        setError(undefined);
        reloadUser();
      },
      (e: Error) => setError(e.message),
    );

  return (
    <Card>
      <CardHeader title="Sign-in" subtitle="With a Jellyfin account. lueur has no accounts of its own." />
      <div className="space-y-6 px-5 pt-5 pb-5">
        <SwitchRow
          label="Require sign-in"
          hint={locked ? "Connect Jellyfin first." : "Off: whoever can open this page can do everything."}
          checked={enabled || asking}
          onChange={(on) => {
            if (locked && on) return;
            // Signing in first proves it works: turning it on can't lock you out.
            if (on && !user?.admin) return setAsking(true);
            setAsking(false);
            save({ enabled: on });
          }}
        />
        {asking && !enabled && (
          <div className="max-w-sm">
            <p className="mb-4 text-sm text-zinc-400">Sign in as a Jellyfin admin to turn it on.</p>
            <LoginForm label="Sign in and turn on" onDone={() => save({ enabled: true }).then(() => setAsking(false))} />
          </div>
        )}
        {enabled && (
          <div>
            <p className="mb-2 text-sm font-medium">Jellyfin users who aren't admins</p>
            <div className="max-w-xs">
              <Segmented label="Jellyfin users who aren't admins" value={users} onChange={(users) => save({ users })} options={USERS} />
            </div>
            <p className="mt-2 text-xs text-zinc-500">{USERS.find((u) => u.value === users)?.hint}</p>
          </div>
        )}
        {error && <Alert>{error}</Alert>}
      </div>
    </Card>
  );
}
