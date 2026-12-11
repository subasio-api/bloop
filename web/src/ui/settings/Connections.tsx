import { useEffect, useState } from 'react';
import { PackageOpen } from 'lucide-react';
import { desktopPeople, type HomeRelayView } from '../../platform/desktopContacts.ts';
import { patch, useBloop } from '../../store.ts';
import { Section, Toggle } from './parts.tsx';

/** Desktop app only: the home relay, "Always hide Tor use", and opening a Capsule. */
export function Connections() {
  const [api] = useState(() => desktopPeople());
  const hideTorUse = useBloop((s) => s.hideTorUse);
  const [relay, setRelay] = useState<HomeRelayView>();
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string>();
  useEffect(() => {
    api?.homeRelay().then(setRelay, () => setRelay(undefined));
  }, [api]);
  if (!api) return null;

  const switchRelay = (on: boolean) => {
    setBusy(true);
    setNote(undefined);
    api
      .homeRelay(on)
      .then(setRelay, (e) => setNote(`The home relay didn’t start: ${String(e)}`))
      .finally(() => setBusy(false));
  };
  const openCapsule = () => {
    setNote(undefined);
    api.openCapsule().then(
      (opened) => opened && setNote(`Saved ${opened.saved.length} from the Capsule to Downloads.`),
      (e) => setNote(`That Capsule didn’t open: ${String(e)}`),
    );
  };

  return (
    <Section title="Connections">
      <Toggle
        label="Home relay"
        about="Your people you trust reach you through this computer when nothing else gets through. It serves no one else, and uses your router."
        checked={relay?.on === true}
        disabled={relay === undefined || busy}
        onChange={switchRelay}
      />
      {relay?.on && (
        <p className="text-[13px] text-muted" data-testid="home-relay-state">
          Running on port {relay.port}.{' '}
          {relay.forwarded
            ? 'Your router forwards it, so it works away from home too.'
            : 'Your router didn’t forward it, so it works on this network only.'}
        </p>
      )}
      <Toggle
        label="Always hide Tor use"
        about="When bloop uses Tor (for people you don’t trust yet), it goes through a bridge so your network can’t tell. Slower to start."
        checked={hideTorUse}
        onChange={(on) => patch({ hideTorUse: on })}
      />
      <p className="mt-2 text-[13px] text-muted">
        Got a .beam file from one of your people? Open it to save what is inside.
      </p>
      <button className="btn btn-quiet self-start" onClick={openCapsule}>
        <PackageOpen size={16} /> Open a Capsule
      </button>
      <p role="status" className="text-[13px] text-muted">
        {note}
      </p>
    </Section>
  );
}
