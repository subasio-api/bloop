import { AnimatePresence, motion } from 'motion/react';
import type { JoinRequest, PeerView } from '../../store.ts';
import { doorAt, rectOf, WALL_ROWS, type Geo } from '../../lib/scene.ts';
import { usePageVisible } from '../../platform/visible.ts';
import { Orb } from '../Orb.tsx';
import { Strand } from '../room/Strand.tsx';

/** Where the n-th person at the door stands: just below it, then along the wall. */
const standAt = (geo: Geo, n: number) => {
  const d = doorAt(geo);
  return { x: d.x + n * geo.cell * 0.85, y: geo.cell * WALL_ROWS + geo.cell * 0.55 };
};

/**
 * People who are not at a desk yet, drawn inside the room. Someone waiting for the host's OK stands
 * at the door (a dashed ring). Someone connecting stands there too, with a pulsing strand to your
 * desk; when they are in, their desk walks them in from the same spot (`PersonDesk`).
 */
export function DoorCrowd({
  geo,
  waiting,
  connecting,
  calm,
}: {
  geo: Geo;
  waiting: JoinRequest[];
  connecting: PeerView[];
  calm: boolean;
}) {
  const visible = usePageVisible();
  const size = Math.round(geo.cell * 0.7);
  const you = rectOf(geo, geo.you);
  const to = { x: you.x + you.w / 2, y: you.y + you.h * 0.35 };
  return (
    <>
      <svg
        width={geo.W}
        height={geo.H}
        className="pointer-events-none absolute inset-0 z-[1]"
        aria-hidden
      >
        {connecting.map((p, i) => {
          const from = standAt(geo, waiting.length + i);
          const path = `M ${from.x} ${from.y} Q ${from.x} ${to.y} ${to.x} ${to.y}`;
          return (
            <g key={p.id} data-testid="door-strand">
              <Strand path={path} from={from} to={to} seed={i} paused={!visible || calm} />
            </g>
          );
        })}
      </svg>
      <AnimatePresence>
      {waiting.map((r, i) => (
        <Figure
          key={r.id}
          testId="door-waiting"
          label={`${r.name} is waiting at the door`}
          at={standAt(geo, i)}
          size={size}
          ring
        >
          <Orb color="var(--c-violet)" kind={r.kind} size={size} />
        </Figure>
      ))}
      {connecting.map((p, i) => (
        <Figure
          key={p.id}
          testId="door-connecting"
          label={`${p.device?.name ?? 'Someone'} is on the way in`}
          at={standAt(geo, waiting.length + i)}
          size={size}
          pulse={!calm}
        >
          <Orb color="var(--c-violet)" kind={p.device?.kind} size={size} />
        </Figure>
      ))}
      </AnimatePresence>
    </>
  );
}

function Figure({
  testId,
  label,
  at,
  size,
  ring,
  pulse,
  children,
}: {
  testId: string;
  label: string;
  at: { x: number; y: number };
  size: number;
  ring?: boolean;
  pulse?: boolean;
  children: React.ReactNode;
}) {
  return (
    <motion.div
      data-testid={testId}
      role="img"
      aria-label={label}
      title={label}
      layout
      initial={{ opacity: 0, scale: 0.6 }}
      animate={pulse ? { opacity: [0.6, 1, 0.6], scale: 1 } : { opacity: 1, scale: 1 }}
      transition={pulse ? { duration: 1.6, repeat: Infinity } : { duration: 0.25 }}
      exit={{ opacity: 0, scale: 0.6 }}
      className="pointer-events-none absolute z-[2] rounded-full"
      style={{
        left: at.x - size / 2,
        top: at.y - size / 2,
        width: size,
        height: size,
        outline: ring ? '2px dashed var(--c-violet)' : undefined,
        outlineOffset: 3,
      }}
    >
      {children}
    </motion.div>
  );
}
