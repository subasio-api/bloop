import { useBloop } from '../../store.ts';
import { cleanName } from '../../lib/people.ts';
import { rectOf, type Geo } from '../../lib/scene.ts';
import { Avatar, DeskItem } from '../RoomParts.tsx';
import { ScoreBadge } from './badges.tsx';

/** Your own desk, front and centre at the bottom of the room. */
export function YouDesk({ geo }: { geo: Geo }) {
  const me = useBloop((s) => s.me);
  const myName = useBloop((s) => cleanName(s.userName));
  const score = useBloop((s) =>
    s.game && s.game.phase !== 'invited' && me && s.game.players.includes(me.key)
      ? (s.game.scores[me.key] ?? 0)
      : undefined,
  );
  const at = rectOf(geo, geo.you);
  return (
    <div
      data-testid="you-orb"
      className="absolute z-10"
      style={{ left: at.x, top: at.y, width: at.w, height: at.h }}
    >
      <div
        className="desk-top absolute grid place-items-center"
        style={{ left: 6, right: 6, top: 0, height: at.h * 0.42 }}
      >
        {me?.kind && <DeskItem kind={me.kind} light="direct" />}
      </div>
      <span className="absolute left-1/2 -translate-x-1/2" style={{ top: at.h * 0.36 }}>
        <Avatar color="var(--c-violet)" size={36} />
      </span>
      <div
        className="absolute left-1/2 flex -translate-x-1/2 flex-col items-center gap-0.5"
        style={{ top: at.h * 0.72 }}
      >
        <span className="rounded-full bg-card px-2 text-sm font-extrabold leading-tight text-text">
          {myName ? `${myName} (you)` : 'You'}
        </span>
        {score !== undefined && <ScoreBadge score={score} />}
      </div>
    </div>
  );
}
