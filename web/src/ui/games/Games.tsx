import { useEffect, useRef, useState } from 'react';
import { Gem, Hand, Scissors, Eraser, Trash2, X } from 'lucide-react';
import { GAMES, DOODLE_COLORS, RPS_MOVES, tttResult, type GameKind, type RpsMove, type Stroke } from '../../lib/games.ts';
import { buildCards, deviceName } from '../../lib/people.ts';
import { patch, useBloop } from '../../store.ts';
import { current, useDevices } from '../hooks.ts';
import type { Game } from '../../lib/gameCtl.ts';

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
    return key === current.mesh?.id.key ? 'You' : (g?.name ?? (d ? deviceName(d, renames) : 'Someone'));
  };
}

const panel = 'surface flex flex-col gap-3 border-[3px] border-edge p-3 sm:p-4';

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
    if (GAMES[kind].wholeRoom) return start(kind, devices.map((d) => d.key));
    if (cards.length === 1) return start(kind, [cards[0].devices[0].key]);
    setChoose(kind);
  };

  return (
    <div data-testid="games-menu" role="group" aria-label="Games" className={panel}>
      <div className="flex items-center gap-3">
        <h2 className="font-display text-xl">{choose ? `${GAMES[choose].label}: who?` : 'Play a game'}</h2>
        <button onClick={close} className="btn btn-quiet ml-auto !py-1">
          Close
        </button>
      </div>
      {choose ? (
        <div className="flex flex-wrap gap-2">
          {cards.map((c) => (
            <button key={c.id} className="btn tone-violet" onClick={() => start(choose, [c.devices[0].key])}>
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
              className="flex flex-col items-start rounded-2xl border-2 border-edge bg-card p-3 text-left hover:bg-bg2 disabled:opacity-50"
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
      className="surface fixed bottom-4 left-1/2 z-50 flex w-[min(92vw,26rem)] -translate-x-1/2 flex-col gap-3 border-[3px] border-edge p-4"
    >
      <p className="font-display text-lg">
        {name(game.host)} wants to play {GAMES[game.kind].label}
      </p>
      <div className="flex gap-2">
        <button autoFocus className="btn tone-lime flex-1" onClick={() => current.mesh?.games.accept()}>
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
    <div data-testid="game" data-kind={game.kind} data-phase={game.phase} role="group" aria-label={GAMES[game.kind].label} className={panel}>
      <div className="flex items-center gap-3">
        <h2 className="font-display text-xl">{GAMES[game.kind].label}</h2>
        <button onClick={close} className="btn btn-quiet ml-auto !py-1">
          <X size={16} /> {over ? 'Close' : 'Leave game'}
        </button>
      </div>
      {game.note && (
        <p data-testid="game-note" role="status" className="rounded-xl bg-bg2 px-3 py-2 text-sm font-bold">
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
      {game.phase === 'play' && game.kind === 'react' && <React_ game={game} name={name} />}
      {game.phase === 'play' && game.kind === 'doodle' && <Doodle game={game} />}
    </div>
  );
}

type Namer = (k: string) => string;

function Again({ game }: { game: Game }) {
  return (
    <button className="btn tone-violet self-start" onClick={() => current.mesh?.games.askAgain()}>
      {game.kind === 'rps' ? 'Next round' : 'Play again'}
    </button>
  );
}

// ---- Tic-tac-toe ----

function Ttt({ game, name }: { game: Game; name: Namer }) {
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
            className="grid size-[4.5rem] place-items-center rounded-2xl border-[3px] border-edge bg-card font-display text-4xl hover:bg-bg2 disabled:cursor-default disabled:hover:bg-card"
            style={{
              color: cell === 'X' ? 'var(--c-pink)' : 'var(--c-cyan)',
              background: line.includes(i) ? 'color-mix(in srgb, var(--c-lime) 30%, var(--card))' : undefined,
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

// ---- Rock paper scissors ----

const RPS_ICON: Record<RpsMove, typeof Hand> = { rock: Gem, paper: Hand, scissors: Scissors };
const cap = (s: string) => s[0].toUpperCase() + s.slice(1);

function Rps({ game, name }: { game: Game; name: Namer }) {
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

// ---- Reaction race ----

function React_({ game, name }: { game: Game; name: Namer }) {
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
        className="grid h-40 w-full place-items-center rounded-3xl border-[3px] border-edge font-display text-3xl transition-[background,box-shadow] duration-100 disabled:cursor-default"
        style={{
          background:
            game.stage === 'go' && mine === undefined
              ? 'var(--c-lime)'
              : mine === 'early'
                ? 'color-mix(in srgb, var(--c-coral) 40%, var(--card))'
                : 'var(--card)',
          color: game.stage === 'go' && mine === undefined ? 'var(--on-lime)' : 'var(--text)',
          boxShadow: game.stage === 'go' && mine === undefined ? '0 0 60px 10px var(--c-lime)' : undefined,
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
        <button className="btn tone-violet self-start" onClick={() => current.mesh?.games.reactStart()}>
          {game.stage === 'done' ? 'Race again' : 'Start the race'}
        </button>
      )}
    </>
  );
}

// ---- Doodle board ----

const COLOR_NAMES = ['black', 'red', 'orange', 'yellow', 'green', 'blue', 'purple', 'pink', 'eraser'];
const PAPER = '#ffffff';

function drawStroke(ctx: CanvasRenderingContext2D, s: Stroke, W: number, H: number) {
  ctx.strokeStyle = s.c === 'erase' ? PAPER : s.c;
  ctx.fillStyle = ctx.strokeStyle;
  ctx.lineWidth = s.w * W * (s.c === 'erase' ? 3 : 1);
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  if (s.p.length === 1) {
    ctx.beginPath();
    ctx.arc(s.p[0][0] * W, s.p[0][1] * H, ctx.lineWidth / 2, 0, Math.PI * 2);
    ctx.fill();
    return;
  }
  ctx.beginPath();
  s.p.forEach(([x, y], i) => (i ? ctx.lineTo(x * W, y * H) : ctx.moveTo(x * W, y * H)));
  ctx.stroke();
}

function Doodle({ game }: { game: Game }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const live = useRef<Stroke | undefined>(undefined);
  const [color, setColor] = useState<(typeof DOODLE_COLORS)[number]>(DOODLE_COLORS[0]);

  const redraw = () => {
    const cv = ref.current;
    const ctx = cv?.getContext('2d');
    if (!cv || !ctx) return;
    ctx.fillStyle = PAPER;
    ctx.fillRect(0, 0, cv.width, cv.height);
    for (const s of game.strokes) drawStroke(ctx, s, cv.width, cv.height);
    if (live.current) drawStroke(ctx, live.current, cv.width, cv.height);
  };
  useEffect(redraw, [game.strokes]);

  const at = (e: React.PointerEvent): [number, number] => {
    const r = ref.current!.getBoundingClientRect();
    return [(e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height];
  };

  return (
    <>
      <canvas
        ref={ref}
        data-testid="doodle-canvas"
        data-strokes={game.strokes.length}
        aria-label="Shared drawing board"
        width={800}
        height={520}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          live.current = { id: crypto.randomUUID(), c: color, w: 0.008, p: [at(e)] };
          redraw();
        }}
        onPointerMove={(e) => {
          if (!live.current || live.current.p.length >= 1500) return;
          live.current.p.push(at(e));
          redraw();
        }}
        onPointerUp={() => {
          const s = live.current;
          live.current = undefined;
          if (s) current.mesh?.games.doodleStroke(s);
        }}
        onPointerCancel={() => {
          live.current = undefined;
          redraw();
        }}
        className="aspect-[800/520] w-full touch-none rounded-2xl border-[3px] border-edge bg-white"
        style={{ cursor: 'crosshair' }}
      />
      <div className="flex flex-wrap items-center gap-2">
        {DOODLE_COLORS.map((c, i) =>
          c === 'erase' ? (
            <button
              key={c}
              aria-pressed={color === c}
              aria-label="Colour: eraser"
              title="Eraser"
              onClick={() => setColor(c)}
              className="grid size-8 place-items-center rounded-full border-[3px] border-edge bg-card text-text"
              style={{ boxShadow: color === c ? '0 0 0 3px var(--card), 0 0 0 5px var(--text)' : undefined }}
            >
              <Eraser size={14} />
            </button>
          ) : (
            <button
              key={c}
              aria-pressed={color === c}
              aria-label={`Colour: ${COLOR_NAMES[i]}`}
              title={COLOR_NAMES[i]}
              onClick={() => setColor(c)}
              className="size-8 rounded-full border-[3px] border-edge"
              style={{
                background: c,
                boxShadow: color === c ? '0 0 0 3px var(--card), 0 0 0 5px var(--text)' : undefined,
              }}
            />
          ),
        )}
        <button className="btn btn-quiet ml-auto !py-1" onClick={() => current.mesh?.games.doodleClear()}>
          <Trash2 size={16} /> Clear board
        </button>
      </div>
    </>
  );
}
