import { useEffect, useState } from 'react';
import { identity } from '../../lib/identity.ts';
import { startPake } from '../../lib/pake.ts';
import { codeContext, codePassword } from '../../lib/pairing/code.ts';
import { signerFromSeed } from '../../lib/pairing/exchange.ts';
import { startPairing, type PairMode, type PairState } from '../../lib/pairing/session.ts';
import { deviceKind, KIND_NAMES } from '../../platform/device.ts';
import { openPairMailbox } from '../../transport/pairMailbox.ts';
import { useBloop } from '../../store.ts';

/** The name the other device will save this one under. */
function myName() {
  const { userName, deviceName } = useBloop.getState();
  return userName || deviceName || KIND_NAMES[deviceKind()];
}

/** Runs a pairing while `mode` is set; a new mode (or a new `attempt`) starts a fresh one. */
export function usePairing(mode: PairMode | undefined, attempt: number): PairState | undefined {
  // Tagged with the run it belongs to, so a new run never shows the last one's state.
  const [current, setCurrent] = useState<{ mode: PairMode; attempt: number; state: PairState }>();
  useEffect(() => {
    if (!mode) return;
    const setState = (state: PairState) => setCurrent({ mode, attempt, state });
    let stop = () => {};
    let cancelled = false;
    void identity().then((me) => {
      if (cancelled) return;
      stop = startPairing(
        mode,
        {
          identity: signerFromSeed(me.secret),
          name: myName(),
          open: openPairMailbox,
          spake: (c) => startPake(codePassword(c), codeContext(c)),
        },
        setState,
      );
    });
    return () => {
      cancelled = true;
      stop();
    };
  }, [mode, attempt]);
  return current && current.mode === mode && current.attempt === attempt ? current.state : undefined;
}
