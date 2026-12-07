import { DoorOpen } from 'lucide-react';
import type { JoinRequest } from '../store.ts';

/** The host's question. Above everything, dialogs included, and it stays until it is answered. */
export function JoinBanner({
  requests,
  onAllow,
  onDeny,
}: {
  requests: JoinRequest[];
  onAllow: (id: string) => void;
  onDeny: (id: string) => void;
}) {
  return (
    <div className="pointer-events-none fixed inset-x-0 top-0 z-[60] flex flex-col items-center gap-2 px-3 pt-[max(0.75rem,env(safe-area-inset-top))]">
      {requests.map((r) => (
        <div
          key={r.id}
          data-testid="join-request"
          role="alertdialog"
          aria-label={`${r.name} wants to join`}
          className="surface pointer-events-auto flex w-full max-w-xl flex-wrap items-center gap-3 border-2 border-violet p-4 shadow-[var(--elev-lg)]"
        >
          <DoorOpen size={22} className="shrink-0" aria-hidden />
          <p className="min-w-0 flex-1 text-lg font-bold">
            <span className="break-words">{r.name}</span> wants to join.
          </p>
          <button onClick={() => onAllow(r.id)} className="btn tone-violet">
            Allow
          </button>
          <button onClick={() => onDeny(r.id)} className="btn btn-quiet">
            Deny
          </button>
        </div>
      ))}
    </div>
  );
}

/** What a newcomer sees instead of the room, until the host answers. */
export function WaitingToBeLetIn({ hostName, hostHere }: { hostName?: string; hostHere: boolean }) {
  return (
    <section
      data-testid="waiting"
      role="status"
      className="surface mx-auto my-auto flex w-full max-w-xl flex-col items-center gap-4 border border-edge p-6 text-center sm:p-10"
    >
      <DoorOpen size={44} aria-hidden />
      <h1 className="font-display text-[28px] leading-tight break-words">
        {hostHere
          ? `Waiting for ${hostName ?? 'the person who made this room'} to let you in…`
          : 'The person who made this room isn’t here right now.'}
      </h1>
      <p className="text-muted">
        {hostHere
          ? 'They’ve been asked. This screen moves on by itself.'
          : 'Keep this open: they’ll be asked as soon as they’re back.'}
      </p>
    </section>
  );
}
