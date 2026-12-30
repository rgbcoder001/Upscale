import { useState } from "react";
import { api, type ToolStatus } from "../lib/api";
import { SETTINGS_HELP } from "../lib/help";
import { Tip } from "../lib/Tip";
import { useQueue } from "../queue/store";

const button = "rounded px-3 py-1.5 text-sm hover:bg-neutral-200 disabled:opacity-40 dark:hover:bg-neutral-800";
const primary = "rounded bg-blue-600 px-3 py-1 text-sm font-medium text-white disabled:opacity-40";

/** Settings → Topaz Video AI (Linux): installs it in Upscale's own folder and opens it to sign in. */
export function TopazSetup({ status, onDone }: { status?: ToolStatus; onDone: () => void }) {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const step = useQueue((s) => s.snapshot.status);

  const run = async (signInOnly: boolean) => {
    setConfirming(false);
    setBusy(true);
    setError(null);
    await api.topazSetup(signInOnly).catch((e) => setError(String(e)));
    setBusy(false);
    onDone();
  };

  return (
    <div>
      <h2 className="pt-4 text-base font-semibold">Topaz Video AI</h2>
      <div className="mt-1 flex items-center gap-3 text-sm">
        <span>
          {status === undefined ? "Checking ..." : status.ok ? `Topaz Video AI ${status.version ?? ""} is installed` : "Not installed: the Topaz profiles need it"}
        </span>
        {status?.ok && (
          <Tip text={SETTINGS_HELP.topazSignIn} as="span" className="inline-block">
            <button type="button" className={button} disabled={busy} onClick={() => run(true)}>
              Open Topaz to sign in
            </button>
          </Tip>
        )}
        {status && !status.ok && !confirming && (
          <Tip text={SETTINGS_HELP.topazSetup} as="span" className="inline-block">
            <button type="button" className={primary} disabled={busy} onClick={() => setConfirming(true)}>
              Set up Topaz
            </button>
          </Tip>
        )}
        {busy && (
          <button type="button" className={button} onClick={() => api.trialCancel()}>
            Stop
          </button>
        )}
      </div>
      {busy && <p className="mt-1 text-sm text-neutral-500">{step || "Starting ..."}</p>}
      {error && <p className="mt-1 text-sm text-red-600">{error}</p>}
      {confirming && (
        <div role="alertdialog" aria-label="Set up Topaz?" className="mt-2 max-w-xl rounded border border-amber-400 bg-amber-50 p-3 text-sm dark:border-amber-700 dark:bg-amber-950">
          <p className="font-semibold">Set up Topaz Video AI 7.1.5?</p>
          <p className="mt-1">
            Upscale downloads Topaz from topazlabs.com, and a third-party build of Wine from GitHub that runs it on Linux. Both are
            checked against fixed SHA-256 hashes and go in Upscale&apos;s own folder (about 3.5 GB). Topaz then opens: sign in with
            your own licence and close it.
          </p>
          <div className="mt-2 flex gap-2">
            <button type="button" className={primary} onClick={() => run(false)}>
              Download and install
            </button>
            <button type="button" className={button} onClick={() => setConfirming(false)}>
              Cancel
            </button>
          </div>
        </div>
      )}
      <p className="mt-0.5 text-xs text-neutral-500">Without a sign-in Topaz watermarks every frame, so Upscale stops instead.</p>
    </div>
  );
}
