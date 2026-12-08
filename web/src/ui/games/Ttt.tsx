import { tttResult } from '../../lib/games.ts';
import type { Game } from '../../lib/gameCtl.ts';
import { current } from '../hooks.ts';
import { Again, type Namer } from './shared.tsx';

export function Ttt({ game, name }: { game: Game; name: Namer }) {
  const me = current.mesh!.id.key;
  const mine = game.host === me ? 'X' : 'O';
  const res = tttResult(game.board);
  const line = typeof res === 'object' ? res.line : [];
  const other = game.players.find((k) => k !== me) ?? '';
  const status = res
    ? res === 'draw'
      ? 'It’s a draw.'
      : game.winner === me
        ? 'You won!'
        : `${name(game.winner!)} won.`
    : game.turn === mine
      ? `Your turn (you are ${mine})`
      : `${name(other)}’s turn…`;
  return (
    <>
      <p data-testid="ttt-status" role="status" className="font-bold">
        {status}
      </p>
      <div className="grid w-60 grid-cols-3 gap-2 self-center">
        {game.board.map((cell, i) => (
          <button
            key={i}
            data-testid="ttt-cell"
            aria-label={`Square ${i + 1}: ${cell ?? 'empty'}`}
            disabled={!!cell || !!res || game.turn !== mine}
            onClick={() => current.mesh?.games.tttPlay(i)}
            className="grid size-[4.5rem] place-items-center rounded-xl border border-edge bg-card font-display text-4xl hover:bg-bg2 disabled:cursor-default disabled:hover:bg-card"
            style={{
              color: cell === 'X' ? 'var(--c-pink)' : 'var(--c-cyan)',
              background: line.includes(i)
                ? 'color-mix(in srgb, var(--c-lime) 30%, var(--card))'
                : undefined,
            }}
          >
            {cell}
          </button>
        ))}
      </div>
      {res && <Again game={game} />}
    </>
  );
}
