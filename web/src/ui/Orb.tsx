import { motion } from 'motion/react';
import { Laptop, Monitor, Smartphone, Tablet } from 'lucide-react';
import type { Kind } from '../platform/device.ts';

function KindIcon({ kind, size = 28 }: { kind: Kind; size?: number }) {
  if (kind === 'iphone' || kind === 'android') return <Smartphone size={size} />;
  if (kind === 'ipad') return <Tablet size={size} />;
  if (kind === 'mac') return <Laptop size={size} />;
  return <Monitor size={size} />;
}

/** A device avatar: a flat circle in the device's colour with the device icon in the centre. */
export function Orb({
  color,
  kind,
  size = 72,
  active = false,
}: {
  color: string;
  kind?: Kind;
  size?: number;
  active?: boolean;
}) {
  return (
    <motion.div
      className="relative grid shrink-0 place-items-center rounded-full"
      style={{
        width: size,
        height: size,
        background: color,
        color: 'var(--outline)',
        boxShadow: 'var(--elev)',
      }}
      whileHover={{ scale: 1.04, transition: { duration: 0.15 } }}
      animate={active ? { scale: [1, 1.05, 1] } : { scale: 1 }}
      transition={active ? { duration: 1.2, repeat: Infinity } : { duration: 0.2, ease: 'easeOut' }}
    >
      {kind && <KindIcon kind={kind} size={size * 0.4} />}
    </motion.div>
  );
}
