// iPhone only plays sound after a tap: the first tap must wake the audio context.
import { afterEach, describe, expect, it, vi } from 'vitest';

function fakeAudio() {
  const calls: string[] = [];
  class Context {
    state = 'suspended';
    destination = {};
    async resume() {
      calls.push('resume');
      this.state = 'running';
    }
    createBuffer = () => ({});
    createBufferSource = () => ({
      connect: () => {},
      start: () => void calls.push('silent sample'),
    });
    decodeAudioData = async () => ({});
  }
  return { Context, calls };
}

async function load(name: 'AudioContext' | 'webkitAudioContext') {
  vi.resetModules();
  const { Context, calls } = fakeAudio();
  const taps = new Map<string, () => void>();
  vi.stubGlobal('AudioContext', undefined);
  vi.stubGlobal(name, Context);
  vi.stubGlobal('addEventListener', (e: string, f: () => void) => taps.set(e, f));
  vi.stubGlobal('fetch', async () => ({ ok: false, status: 404 }));
  const sound = await import('./sound.ts');
  sound.initSound();
  return { sound, calls, tap: () => taps.get('touchend')!() };
}

afterEach(() => void vi.unstubAllGlobals());

describe('audio unlock', () => {
  it('wakes the audio on the first tap, once', async () => {
    const { calls, tap } = await load('AudioContext');
    tap();
    tap();
    expect(calls).toEqual(['resume', 'silent sample']);
  });

  it('works on an iPhone that only has the prefixed audio context', async () => {
    const { calls, tap, sound } = await load('webkitAudioContext');
    tap();
    expect(calls).toContain('resume');
    expect(await sound.audioState()).toBe('running');
  });
});
