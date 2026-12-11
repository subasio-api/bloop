import { describe, expect, it } from 'vitest';
import { NostrKey, type NostrEvent } from './event.ts';
import { LobbyDesk, lobbyEvent, openLobby, type LobbyWire } from './lobby.ts';
import { lobbyKeys } from './roomKeys.ts';

const SECRET = 'AAECAwQFBgcICQoLDA0ODw';

function desk(room: { paused?: number; allow?: boolean } = {}) {
  const sent: NostrEvent[] = [];
  const d = new LobbyDesk(
    SECRET,
    {
      mayAnswer: () => room.allow ?? true,
      spokenPausedUntil: () => room.paused,
    },
    (e) => sent.push(e),
  );
  return { d, sent };
}

async function ask(words = 'tiger-moon', nameplate = '42') {
  const me = new NostrKey();
  const keys = await lobbyKeys(nameplate, words);
  return { me, keys, ev: await lobbyEvent(keys, me, { t: 'ask' }) };
}

/** What the asker reads from the desk's answers. */
async function answers(sent: NostrEvent[], words = 'tiger-moon') {
  const keys = await lobbyKeys('42', words);
  return Promise.all(sent.map((e) => openLobby(keys, e))) as Promise<(LobbyWire | undefined)[]>;
}

describe('the lobby', () => {
  it('the host answers someone with the spoken code with the room secret, for them alone', async () => {
    const { d, sent } = desk();
    await d.setWords('42', 'tiger-moon');
    const a = await ask();
    expect(d.topic).toBe(a.keys.topic);
    await d.handle(a.ev);
    expect(await answers(sent)).toEqual([{ t: 'secret', to: a.me.pubkey, s: SECRET }]);
  });

  it('a wrong word reaches another lobby, which nobody answers', async () => {
    const { d, sent } = desk();
    await d.setWords('42', 'tiger-moon');
    const wrong = await ask('tiger-sun');
    expect(wrong.keys.topic).not.toBe(d.topic);
    await d.handle(wrong.ev);
    expect(sent).toHaveLength(0);
  });

  it('after the words change, the old ones find nobody and the new ones do', async () => {
    const { d, sent } = desk();
    await d.setWords('42', 'tiger-moon');
    await d.setWords('42', 'zebra-sun');
    await d.handle((await ask('tiger-moon')).ev);
    expect(sent).toHaveLength(0);
    const fresh = await ask('zebra-sun');
    await d.handle(fresh.ev);
    expect((await answers(sent, 'zebra-sun'))[0]).toMatchObject({ t: 'secret', s: SECRET });
  });

  it('while spoken joins are paused it says until when, and never gives the secret', async () => {
    const { d, sent } = desk({ paused: 5_000 });
    await d.setWords('42', 'tiger-moon');
    const a = await ask();
    await d.handle(a.ev);
    expect(await answers(sent)).toEqual([{ t: 'paused', to: a.me.pubkey, until: 5_000 }]);
  });

  it('says nothing to an asker over its limit', async () => {
    const { d, sent } = desk({ allow: false });
    await d.setWords('42', 'tiger-moon');
    await d.handle((await ask()).ev);
    expect(sent).toHaveLength(0);
  });

  it('ignores answers and events that are not lobby messages', async () => {
    const { d, sent } = desk();
    await d.setWords('42', 'tiger-moon');
    const keys = await lobbyKeys('42', 'tiger-moon');
    const other = new NostrKey();
    await d.handle(await lobbyEvent(keys, other, { t: 'secret', to: 'x', s: SECRET }));
    expect(sent).toHaveLength(0);
  });
});
