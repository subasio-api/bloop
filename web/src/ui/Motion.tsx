import type { ReactNode } from 'react';
import { MotionConfig } from 'motion/react';
import { useBloop } from '../store.ts';

/** Reduce effects (or the OS setting) turns off movement in every animation; fades stay. */
export function Motion({ children }: { children: ReactNode }) {
  const reduce = useBloop((s) => s.reduceDecor);
  return <MotionConfig reducedMotion={reduce ? 'always' : 'user'}>{children}</MotionConfig>;
}
