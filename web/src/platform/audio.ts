/** Older iPhones only have the prefixed name. */
export const audioContextClass = () =>
  globalThis.AudioContext ??
  (globalThis as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
