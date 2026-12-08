import { motion } from 'motion/react';
import { Copy, QrCode } from 'lucide-react';
import { CopyButton } from '../CopyButton.tsx';
import { QrDialog } from '../QrDialog.tsx';
import { CodeTile } from './CodeTile.tsx';

function Pulse({ text }: { text: string }) {
  return (
    <motion.p
      initial={{ opacity: 0 }}
      animate={{ opacity: [0.6, 1, 0.6] }}
      transition={{ duration: 2, repeat: Infinity }}
      className="surface border-2 border-dashed border-line p-4 font-bold text-muted"
    >
      {text}
    </motion.p>
  );
}

/** Nobody else is here yet: the code is the only thing on screen. */
export function EmptyRoom({ link, tiles }: { link: string; tiles: string[] }) {
  return (
    <section
      aria-label="Invite someone"
      className="surface mx-auto my-auto flex w-full max-w-2xl flex-col items-center gap-5 border border-edge p-6 text-center sm:p-10"
    >
      <h1 className="font-display text-[28px] leading-tight">
        Share this code to bring someone in
      </h1>
      <div className="flex flex-wrap items-center justify-center gap-2 sm:gap-3" aria-hidden>
        <CodeTile big text={tiles[0]} />
        <CodeTile big text={tiles[1]} />
        <CodeTile big text={tiles[2]} />
      </div>
      <div className="flex flex-wrap justify-center gap-3">
        <CopyButton text={link} label="Copy link" icon={<Copy size={18} />} />
        <QrDialog link={link}>
          <button className="btn btn-quiet">
            <QrCode size={18} /> QR
          </button>
        </QrDialog>
      </div>
      <Pulse text="Waiting for someone to join…" />
    </section>
  );
}
