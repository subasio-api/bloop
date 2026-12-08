/** One of the three parts of the room code. */
export function CodeTile({ text, big = false }: { text: string; big?: boolean }) {
  return (
    <span
      className={`rounded-lg bg-bg2 font-bold tracking-tight text-text ${big ? 'px-4 py-2 text-3xl' : 'px-2.5 py-1 text-lg sm:text-xl'}`}
    >
      {text}
    </span>
  );
}
