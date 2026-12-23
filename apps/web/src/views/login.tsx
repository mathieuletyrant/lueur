import { Logo } from "../components/layout/Logo";
import { LoginForm } from "../components/LoginForm";
import { Card } from "../ui";

/** The whole page until someone signs in. */
export function LoginView({ onDone }: { onDone: () => void }) {
  return (
    <div className="grid min-h-dvh place-items-center p-4">
      <Card className="w-full max-w-sm p-6">
        <div className="mb-1 flex items-center gap-2.5">
          <Logo />
          <h1 className="text-[17px] font-semibold tracking-tight">lueur</h1>
        </div>
        <p className="mb-5 text-sm text-zinc-500">Sign in with your Jellyfin account.</p>
        <LoginForm onDone={onDone} />
      </Card>
    </div>
  );
}
