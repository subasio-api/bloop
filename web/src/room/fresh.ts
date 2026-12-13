import type { RoomCode } from '@bloop/shared';
import type { useBloop } from '../store.ts';

type State = ReturnType<typeof useBloop.getState>;

/** The room part of the app state when a room starts: nothing from an earlier room carries over. */
export function freshRoom(code: RoomCode, me: State['me']): Partial<State> {
  return {
    status: 'connecting',
    error: undefined,
    code,
    me,
    peers: {},
    inbox: [],
    chat: [],
    sending: {},
    transferErrors: [],
    joined: [],
    toast: undefined,
    host: false,
    locked: false,
    waiting: false,
    hostName: undefined,
    joinRequests: [],
    warning: undefined,
    spokenPausedUntil: undefined,
    keyChanged: {},
    roomDecor: undefined,
    decorating: false,
    game: undefined,
    gaming: false,
  };
}
