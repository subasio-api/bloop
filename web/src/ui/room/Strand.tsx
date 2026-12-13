import { useId } from 'react';

/** The five strand colours in order; the gradient repeats, so sliding it shifts the colours along the strand. */
const STOPS = ['1', '2', '3', '4', '5', '1'];

/**
 * One glowing fiber strand: a gradient line, and while `flow` is on a slow colour shift and a bright
 * tip that travels from `from` to `to`. An idle strand (`flow` off) stands still. Colours and glow come
 * from the `--strand-*` tokens. The motion stops when `paused` (the page is hidden), through CSS
 * (`.strand-tip`) and the SVG clock (see `Fiber`).
 */
export function Strand({
  path,
  from,
  to,
  seed,
  paused,
  flow = true,
}: {
  path: string;
  from: { x: number; y: number };
  to: { x: number; y: number };
  /** Offsets each strand's tip and colours so strands don't pulse together. */
  seed: number;
  paused: boolean;
  flow?: boolean;
}) {
  const id = useId();
  const span = Math.max(40, Math.hypot(to.x - from.x, to.y - from.y));
  const offset = (seed % 5) * (span / 5);
  return (
    <>
      <defs>
        <linearGradient
          id={id}
          gradientUnits="userSpaceOnUse"
          x1={from.x - offset}
          y1={from.y}
          x2={from.x - offset + span}
          y2={to.y}
          spreadMethod="repeat"
        >
          {STOPS.map((n, i) => (
            <stop key={i} offset={i / (STOPS.length - 1)} style={{ stopColor: `var(--strand-${n})` }} />
          ))}
          {flow && (
            <animateTransform
              attributeName="gradientTransform"
              type="translate"
              from="0 0"
              to={`${span} 0`}
              dur="14s"
              repeatCount="indefinite"
            />
          )}
        </linearGradient>
      </defs>
      <path
        d={path}
        fill="none"
        stroke={`url(#${id})`}
        strokeWidth={5}
        strokeLinecap="round"
        style={{ opacity: 'calc(var(--strand-glow) * 0.35)', filter: 'blur(3px)' }}
      />
      <path d={path} fill="none" stroke={`url(#${id})`} strokeWidth={2} strokeLinecap="round" />
      {flow && (
        <path
          className="strand-tip"
          data-paused={paused}
          d={path}
          pathLength={100}
          fill="none"
          stroke="var(--strand-tip)"
          strokeWidth={3.5}
          strokeLinecap="round"
          strokeDasharray="2 98"
          style={{ animationDelay: `${-(seed % 7) * 0.45}s` }}
        />
      )}
    </>
  );
}
