// Confetti is drawn on a canvas, so it can't use CSS variables: these are the palette's literal colours.
const COLORS = ['#7c4dff', '#ff3d8b', '#ff6b4a', '#ffc83d', '#6ee04a', '#22c7f0', '#2ee6b8'];

/** Palette-coloured burst when a transfer finishes. Skipped for people who asked for less motion. */
export function celebrate() {
  void import('canvas-confetti').then(({ default: confetti }) =>
    confetti({
      particleCount: 90,
      spread: 75,
      startVelocity: 38,
      ticks: 140,
      origin: { y: 0.35 },
      colors: COLORS,
      disableForReducedMotion: true,
    }),
  );
}
