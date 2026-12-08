import type { Game } from '../../lib/gameCtl.ts';
import { current } from '../hooks.ts';

/** A device key as the name to show ("You" for this device). */
export type Namer = (k: string) => string;

export function Again({ game }: { game: Game }) {
  return (
    <button className="btn tone-violet self-start" onClick={() => current.mesh?.games.askAgain()}>
      {game.kind === 'rps' ? 'Next round' : 'Play again'}
    </button>
  );
}
