import type { Game } from '../../lib/gameCtl.ts';
import { current } from '../hooks.ts';
import type { Namer } from './shared.tsx';

/** The reaction race: a big pad to tap when it glows, and everyone's times. */
export function ReactionPad({ game, name }: { game: Game; name: Namer }) {
  const me = current.mesh!.id.key;
  const isHost = game.host === me;
  const mine = game.times[me];
  const label =
    game.stage === 'go'
      ? mine === undefined
        ? 'TAP!'
        : `${mine} ms`
      : game.stage === 'wait'
        ? mine === 'early'
          ? 'Too early!'
          : 'Wait for the glow…'
        : game.stage === 'done'
          ? game.winner === 'draw'
            ? 'Nobody won this round'
            : game.winner === me
              ? 'You won!'
              : `${name(game.winner!)} won`
          : isHost
            ? 'Ready when you are'
            : 'Waiting for the host to start';
  const live = game.stage === 'wait' || game.stage === 'go';
  const glowing = game.stage === 'go' && mine === undefined;
  const ranked = Object.entries(game.times).sort(([, a], [, b]) =>
    typeof a === 'number' && typeof b === 'number' ? a - b : typeof a === 'number' ? -1 : 1,
  );
  return (
    <>
      <button
        data-testid="react-pad"
        data-stage={game.stage}
        disabled={!live}
        onPointerDown={(e) => {
          // Pointer down, not click: it is faster and fairer.
          if (e.button === 0 || e.pointerType !== 'mouse') current.mesh?.games.reactTap();
        }}
        onKeyDown={(e) => {
          if (e.key === ' ' || e.key === 'Enter') {
            e.preventDefault();
            current.mesh?.games.reactTap();
          }
        }}
        className="grid h-40 w-full place-items-center rounded-xl border border-edge font-display text-3xl transition-[background,box-shadow] duration-100 disabled:cursor-default"
        style={{
          background: glowing
            ? 'var(--c-lime)'
            : mine === 'early'
              ? 'color-mix(in srgb, var(--c-coral) 40%, var(--card))'
              : 'var(--card)',
          color: glowing ? 'var(--on-lime)' : 'var(--text)',
          boxShadow: glowing ? '0 0 60px 10px var(--c-lime)' : undefined,
        }}
      >
        {label}
      </button>
      {ranked.length > 0 && (
        <ol data-testid="react-times" className="m-0 flex list-none flex-col gap-1 p-0 text-sm">
          {ranked.map(([k, t]) => (
            <li key={k} className="flex justify-between gap-4 rounded-lg bg-bg2 px-3 py-1">
              <span className="font-bold">{name(k)}</span>
              <span>{typeof t === 'number' ? `${t} ms` : 'False start'}</span>
            </li>
          ))}
        </ol>
      )}
      {isHost && !live && (
        <button
          className="btn tone-violet self-start"
          onClick={() => current.mesh?.games.reactStart()}
        >
          {game.stage === 'done' ? 'Race again' : 'Start the race'}
        </button>
      )}
    </>
  );
}
