import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { STAY_MS, onLeaving } from './leaving.ts';

let page: EventTarget;
const fire = (type: string, persisted = false) => page.dispatchEvent(Object.assign(new Event(type), { persisted }));

beforeEach(() => {
  page = new EventTarget();
  vi.stubGlobal('addEventListener', page.addEventListener.bind(page));
  vi.stubGlobal('removeEventListener', page.removeEventListener.bind(page));
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('onLeaving', () => {
  it('says goodbye at beforeunload, while Firefox still lets a socket send, and only once per leave', () => {
    const leave = vi.fn();
    const back = vi.fn();
    onLeaving(leave, back);
    fire('beforeunload');
    expect(leave).toHaveBeenCalledTimes(1);
    fire('pagehide');
    expect(leave).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(STAY_MS * 2);
    expect(back).not.toHaveBeenCalled();
  });

  it('says goodbye at pagehide where no beforeunload came (a phone switching tabs, Safari)', () => {
    const leave = vi.fn();
    onLeaving(leave, vi.fn());
    fire('pagehide');
    expect(leave).toHaveBeenCalledTimes(1);
  });

  it('says hello again when the page is still here after beforeunload (the leave was cancelled)', () => {
    const leave = vi.fn();
    const back = vi.fn();
    onLeaving(leave, back);
    fire('beforeunload');
    vi.advanceTimersByTime(STAY_MS);
    expect(back).toHaveBeenCalledTimes(1);
    // A later real leave says goodbye again.
    fire('pagehide');
    expect(leave).toHaveBeenCalledTimes(2);
  });

  it('says hello again back from the back/forward cache, and goodbye on the next leave', () => {
    const leave = vi.fn();
    const back = vi.fn();
    onLeaving(leave, back);
    fire('pagehide');
    fire('pageshow', false);
    expect(back).not.toHaveBeenCalled();
    fire('pageshow', true);
    expect(back).toHaveBeenCalledTimes(1);
    fire('beforeunload');
    expect(leave).toHaveBeenCalledTimes(2);
  });

  it('stops listening when stopped', () => {
    const leave = vi.fn();
    const back = vi.fn();
    const stop = onLeaving(leave, back);
    fire('beforeunload');
    stop();
    vi.advanceTimersByTime(STAY_MS);
    fire('pagehide');
    fire('pageshow', true);
    expect(leave).toHaveBeenCalledTimes(1);
    expect(back).not.toHaveBeenCalled();
  });
});
