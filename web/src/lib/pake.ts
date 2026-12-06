import init, { Pake } from '../pake/pkg/bloop_pake.js';

let ready: Promise<unknown> | undefined;

/** Starts a symmetric SPAKE2 exchange. The context binds it to this room and this pair of devices. */
export async function startPake(password: string, context: string): Promise<Pake> {
  await (ready ??= init());
  return new Pake(password, context);
}
