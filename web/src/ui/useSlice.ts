import { useShallow } from 'zustand/react/shallow';
import { useBloop } from '../store.ts';

type State = ReturnType<typeof useBloop.getState>;

/**
 * The named parts of the app state. The screen redraws only when one of them changes. `useBloop()`
 * with no selector redraws on every change of anything, which with a hundred files arriving meant
 * every card redrew for every progress update.
 */
export function useSlice<K extends keyof State>(...keys: K[]): Pick<State, K> {
  return useBloop(useShallow((s) => Object.fromEntries(keys.map((k) => [k, s[k]])) as Pick<State, K>));
}
