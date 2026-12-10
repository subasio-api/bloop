import { afterEach, describe, expect, it, vi } from 'vitest';

// Hashing, sounds and confetti are not what is checked here.
vi.mock('../lib/storage.ts', () => ({ hashFile: async () => 'h' }));
vi.mock('../lib/sound.ts', () => ({ bloop: () => {} }));
vi.mock('../lib/confetti.ts', () => ({ celebrate: () => {} }));

const { Sender } = await import('./sender.ts');

afterEach(() => vi.restoreAllMocks());

describe('Sender: asking for a file again', () => {
  it('sends it again only to a device it went to', async () => {
    vi.spyOn(crypto, 'randomUUID').mockReturnValue('0000-f1' as ReturnType<typeof crypto.randomUUID>);
    // Nobody is connected, so the files wait in the queue.
    const sender = new Sender(() => undefined, null);
    await sender.sendFiles([new File(['hello'], 'plan.pdf')], ['k-alex', 'k-sam']);
    expect(sender.resend('k-alex', '0000-f1')).toBe(true);
    expect(sender.resend('k-sam', '0000-f1')).toBe(true);
    // Another device in the room that learned the id (it was not sent this file).
    expect(sender.resend('k-eve', '0000-f1')).toBe(false);
    expect(sender.resend('k-alex', 'unknown')).toBe(false);
  });
});
