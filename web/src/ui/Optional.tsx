import { Component, Suspense, type ReactNode } from 'react';
import { isChunkLoadError } from '../lib/chunkLoad.ts';

/**
 * A part of the room fetched on demand that the room can do without (furniture, wallpaper, games, the
 * decorate editor). If its code can't be loaded, only that part stays hidden: the room, and every
 * connection in it, carries on. Any other error is a real bug and still goes up as before.
 */
export class Optional extends Component<{ children: ReactNode }, { error?: unknown }> {
  state: { error?: unknown } = {};

  static getDerivedStateFromError(error: unknown) {
    return { error };
  }

  componentDidCatch(error: unknown) {
    if (isChunkLoadError(error)) console.warn('bloop: part of the room could not be loaded', String(error));
  }

  render() {
    const { error } = this.state;
    if (error === undefined) return <Suspense fallback={null}>{this.props.children}</Suspense>;
    if (isChunkLoadError(error)) return null;
    throw error;
  }
}
