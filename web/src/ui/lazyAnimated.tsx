import { lazy, type ComponentType } from 'react';

/**
 * A part of the app loaded on demand that animates with `motion`. The library comes with it, inside the
 * shared motion settings, so the first screen never downloads it. Anything using `motion` goes through here.
 */
export function lazyAnimated<P extends object>(load: () => Promise<ComponentType<P>>) {
  return lazy(async () => {
    const [Part, { Motion }] = await Promise.all([load(), import('./Motion.tsx')]);
    return {
      default: (props: P) => (
        <Motion>
          <Part {...props} />
        </Motion>
      ),
    };
  });
}
