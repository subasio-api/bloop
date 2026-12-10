import { patch, useBloop } from '../store.ts';
import { current, useDevices } from './hooks.ts';

/** Accepts every file `from` still has waiting for an answer. */
function acceptAllFrom(from: string) {
  for (const i of useBloop.getState().inbox)
    if (i.from === from && i.file?.status === 'offered') current.mesh?.receiver.acceptOffer(i.id);
}

/**
 * The answers to a file offered with "Ask me before receiving files" on: Accept, Decline, and
 * "Always accept from <name>", which takes this file and every later one from that device.
 */
export function OfferButtons({ id, from, name, color }: { id: string; from: string; name: string; color: string }) {
  const device = useDevices().find((d) => d.key === from);
  const keyChanged = useBloop((s) => !!s.keyChanged[from]);
  const always = () => {
    if (!device) return;
    current.mesh?.receiver.acceptOffer(id);
    // The saving code (key agreement included) loads on first use, as "Save to my people" does.
    void import('../room/alwaysAccept.ts')
      .then(({ alwaysAcceptFrom }) => alwaysAcceptFrom(device, { name, color }))
      .then((saved) => saved && acceptAllFrom(from))
      .catch(() => patch({ warning: `Couldn’t save “Always accept from ${name}” on this device. Try again.` }));
  };
  return (
    <div className="flex flex-wrap gap-2 self-center">
      <button
        data-testid="accept-file"
        onClick={() => current.mesh?.receiver.acceptOffer(id)}
        className="btn tone-lime min-h-11 !py-1.5"
      >
        Accept
      </button>
      <button
        data-testid="decline-file"
        onClick={() => current.mesh?.receiver.declineOffer(id)}
        className="btn-ghost min-h-11 !py-1.5"
      >
        Decline
      </button>
      {device && !keyChanged && (
        <button data-testid="always-accept" onClick={always} className="btn-ghost min-h-11 !py-1.5">
          Always accept from {name}
        </button>
      )}
    </div>
  );
}
