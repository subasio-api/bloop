import { Gem, Hand, Scissors } from 'lucide-react';
import { RPS_MOVES, type RpsMove } from '../../lib/games.ts';
import type { Game } from '../../lib/gameCtl.ts';
import { current } from '../hooks.ts';
import { Again, type Namer } from './shared.tsx';

const RPS_ICON: Record<RpsMove, typeof Hand> = { rock: Gem, paper: Hand, scissors: Scissors };
const cap = (s: string) => s[0].toUpperCase() + s.slice(1);

export function Rps({ game, name }: { game: Game; name: Namer }) {
  const me = current.mesh!.id.key;
  const other = game.players.find((k) => k !== me) ?? '';
  const done = game.round === 'done';
  const status = done
    ? game.winner === 'draw'
      ? 'A tie.'
      : game.winner === me
        ? 'You win this round!'
        : `${name(game.winner!)} wins this round.`
    : game.pick
      ? `You picked. Waiting for ${name(other)}…`
      : 'Pick one';
  return (
    <>
      <p data-testid="rps-status" role="status" className="font-bold">
        {status}
      </p>
      <div className="flex flex-wrap gap-2">
        {RPS_MOVES.map((m) => {
          const Icon = RPS_ICON[m];
          return (
            <button
              key={m}
              data-testid={`rps-${m}`}
              aria-pressed={game.pick === m}
              disabled={!!game.pick || done}
              onClick={() => current.mesh?.games.rpsPick(m)}
              className="btn tone-violet"
              style={{ opacity: game.pick && game.pick !== m ? 0.4 : 1 }}
            >
              <Icon size={18} /> {cap(m)}
            </button>
          );
        })}
      </div>
      {done && (
        <p data-testid="rps-reveal" className="text-sm text-muted">
          You: {cap(game.reveals[me])} · {name(other)}: {cap(game.reveals[other])}
        </p>
      )}
      {done && <Again game={game} />}
    </>
  );
}
