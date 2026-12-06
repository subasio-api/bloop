import init, { Pake } from '../pake/pkg/bloop_pake.js';

let ready: Promise<unknown> | undefined;

/** Starts fetching the wasm early (Join/Create screens) so the first key exchange doesn't wait for it. */
export function preloadPake() {
  void (ready ??= init());
}

/** Starts a symmetric SPAKE2 exchange. The context binds it to this room and this pair of devices. */
export async function startPake(password: string, context: string): Promise<Pake> {
  await (ready ??= init());
  return new Pake(password, context);
}
