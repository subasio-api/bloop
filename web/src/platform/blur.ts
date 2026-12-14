/** Sets data-blur on <html> while the window is not in front, so decorative motion (the wordmark) pauses. */
export function initBlur(root: HTMLElement = document.documentElement, target: Window = window): () => void {
  const set = (blurred: boolean) => {
    root.dataset.blur = blurred ? 'true' : 'false';
  };
  const onBlur = () => set(true);
  const onFocus = () => set(false);
  set(typeof document !== 'undefined' && !document.hasFocus());
  target.addEventListener('blur', onBlur);
  target.addEventListener('focus', onFocus);
  return () => {
    target.removeEventListener('blur', onBlur);
    target.removeEventListener('focus', onFocus);
  };
}
