import { useState } from 'react';
import { X } from 'lucide-react';
import { GAMES, type GameKind } from '../../lib/games.ts';
import { buildCards, personName } from '../../lib/people.ts';
import { patch, useBloop } from '../../store.ts';
import { current, useDevices } from '../hooks.ts';
import type { Game } from '../../lib/gameCtl.ts';
import { Doodle } from './Doodle.tsx';
import { ReactionPad } from './ReactionPad.tsx';
import { Rps } from './Rps.tsx';
import { Ttt } from './Ttt.tsx';

/** Everything about the minigames that shows on screen. Fetched only when someone opens Games or is challenged. */
export default function Games() {
  const game = useBloop((s) => s.game);
  const gaming = useBloop((s) => s.gaming);
  if (game?.phase === 'invited') return <Invite game={game} />;
  if (game) return <Play game={game} />;
  if (gaming) return <Menu />;
  return null;
}

function useName() {
  const { known, renames, groups } = useBloop();
  return (key: string) => {
    const g = groups.find((x) => x.members.includes(key));
    const d = known[key];
    return key === current.mesh?.id.key
      ? 'You'
      : (g?.name ?? (d ? personName(d, renames) : 'Someone'));
  };
}

const panel = 'surface flex flex-col gap-3 border border-edge p-3 sm:p-4';

function Menu() {
  const devices = useDevices();
  const { groups, renames } = useBloop();
  const cards = buildCards(devices, groups, renames);
  const [choose, setChoose] = useState<GameKind>();
  const close = () => patch({ gaming: false });

  const start = (kind: GameKind, keys: string[]) => {
    patch({ gaming: false });
    current.mesh?.games.challenge(kind, keys);
  };
  const pick = (kind: GameKind) => {
    if (GAMES[kind].wholeRoom)
      return start(
        kind,
        devices.map((d) => d.key),
      );
    if (cards.length === 1) return start(kind, [cards[0].devices[0].key]);
    setChoose(kind);
  };

  return (
    <div data-testid="games-menu" role="group" aria-label="Games" className={panel}>
      <div className="flex items-center gap-3">
        <h2 className="font-display text-xl">
          {choose ? `${GAMES[choose].label}: who?` : 'Play a game'}
        </h2>
        <button onClick={close} className="btn btn-quiet ml-auto !py-1">
          Close
        </button>
      </div>
      {choose ? (
        <div className="flex flex-wrap gap-2">
          {cards.map((c) => (
            <button
              key={c.id}
              className="btn tone-violet"
              onClick={() => start(choose, [c.devices[0].key])}
            >
              {c.name}
            </button>
          ))}
          <button className="btn btn-quiet" onClick={() => setChoose(undefined)}>
            Back
          </button>
        </div>
      ) : (
        <div className="grid gap-2 sm:grid-cols-2">
          {(Object.keys(GAMES) as GameKind[]).map((k) => (
            <button
              key={k}
              disabled={!devices.length}
              onClick={() => pick(k)}
              className="flex flex-col items-start rounded-xl border-2 border-edge bg-card p-3 text-left hover:bg-bg2 disabled:opacity-50"
            >
              <span className="font-display text-lg">{GAMES[k].label}</span>
              <span className="text-sm text-muted">
                {GAMES[k].blurb}
                {GAMES[k].wholeRoom ? ' · whole room' : ' · 2 players'}
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

function Invite({ game }: { game: Game }) {
  const name = useName();
  return (
    <div
      role="alertdialog"
      aria-label="Game invite"
      data-testid="game-invite"
      className="surface fixed bottom-4 left-1/2 z-50 flex w-[min(92vw,26rem)] -translate-x-1/2 flex-col gap-3 border border-edge p-4"
    >
      <p className="font-display text-lg">
        {name(game.host)} wants to play {GAMES[game.kind].label}
      </p>
      <div className="flex gap-2">
        <button
          autoFocus
          className="btn tone-lime flex-1"
          onClick={() => current.mesh?.games.accept()}
        >
          Accept
        </button>
        <button className="btn btn-quiet flex-1" onClick={() => current.mesh?.games.decline()}>
          Decline
        </button>
      </div>
    </div>
  );
}

function Play({ game }: { game: Game }) {
  const ctl = current.mesh?.games;
  const name = useName();
  const over = game.phase === 'over';
  const close = () => ctl?.leave();
  return (
    <div
      data-testid="game"
      data-kind={game.kind}
      data-phase={game.phase}
      role="group"
      aria-label={GAMES[game.kind].label}
      className={panel}
    >
      <div className="flex items-center gap-3">
        <h2 className="font-display text-xl">{GAMES[game.kind].label}</h2>
        <button onClick={close} className="btn btn-quiet ml-auto !py-1">
          <X size={16} /> {over ? 'Close' : 'Leave game'}
        </button>
      </div>
      {game.note && (
        <p
          data-testid="game-note"
          role="status"
          className="rounded-xl bg-bg2 px-3 py-2 text-sm font-bold"
        >
          {game.note}
        </p>
      )}
      {game.phase === 'waiting' && (
        <p role="status" className="text-muted">
          {game.host === current.mesh?.id.key
            ? game.asked.length
              ? `Waiting for ${game.asked.map(name).join(', ')} to say yes…`
              : 'Waiting for others to join…'
            : 'Joining the game…'}
        </p>
      )}
      {game.phase === 'play' && game.kind === 'ttt' && <Ttt game={game} name={name} />}
      {game.phase === 'play' && game.kind === 'rps' && <Rps game={game} name={name} />}
      {game.phase === 'play' && game.kind === 'react' && <ReactionPad game={game} name={name} />}
      {game.phase === 'play' && game.kind === 'doodle' && <Doodle game={game} />}
    </div>
  );
}
