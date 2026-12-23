import { useState } from "react";
import { api, type User } from "../api";
import { Alert, Button, Field, Input } from "../ui";

/** A Jellyfin user name and password; Jellyfin checks them, lueur keeps neither. */
export function LoginForm({ label = "Sign in", onDone }: { label?: string; onDone: (user: User) => void }) {
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();

  const submit = async () => {
    setBusy(true);
    setError(undefined);
    try {
      onDone(await api.login(name, password));
    } catch (e) {
      setError((e as Error).message);
      setPassword("");
    } finally {
      setBusy(false);
    }
  };

  return (
    <form className="space-y-4" onSubmit={(e) => (e.preventDefault(), submit())}>
      <Field label="Jellyfin user">
        <Input name="username" value={name} onChange={(e) => setName(e.target.value)} autoComplete="username" autoCapitalize="none" spellCheck={false} />
      </Field>
      <Field label="Password">
        <Input name="password" type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="current-password" />
      </Field>
      {error && <Alert>{error}</Alert>}
      <Button type="submit" variant="primary" loading={busy} disabled={!name.trim()}>{label}</Button>
    </form>
  );
}
