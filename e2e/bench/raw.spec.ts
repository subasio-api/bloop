// The ceiling: what a bare WebRTC data channel moves between Edge and Brave on this PC, with none of
// bloop's code (no encryption, hashing, storage or UI). Tells our own cost apart from the browser's.
import { test, type Page } from '@playwright/test';
import { person, type Person } from '../human/harness.ts';

const MB = 1024 * 1024;
const TOTAL = 200 * MB;
const people: Person[] = [];
test.afterEach(async () => {
  await Promise.all(people.splice(0).map((p) => p.close()));
});

interface Raw {
  pcs: RTCPeerConnection[];
  channels: RTCDataChannel[];
  got: number;
}
type W = { raw: Raw };

/** `links` separate connections, each with `perLink` channels. Returns each connection's local description. */
function setUp(page: Page, links: number, perLink: number, offers?: RTCSessionDescriptionInit[]) {
  return page.evaluate(
    async ({ links, perLink, offers }) => {
      const raw: Raw = ((window as unknown as W).raw = { pcs: [], channels: [], got: 0 });
      const out: RTCSessionDescriptionInit[] = [];
      for (let i = 0; i < links; i++) {
        const pc = new RTCPeerConnection();
        raw.pcs.push(pc);
        for (let id = 0; id < perLink; id++) {
          const ch = pc.createDataChannel(`c${id}`, { negotiated: true, id });
          ch.binaryType = 'arraybuffer';
          ch.onmessage = (e) => (raw.got += (e.data as ArrayBuffer).byteLength);
          raw.channels.push(ch);
        }
        if (offers) await pc.setRemoteDescription(offers[i]);
        await pc.setLocalDescription();
        await new Promise<void>((done) => {
          const look = () => pc.iceGatheringState === 'complete' && done();
          pc.onicegatheringstatechange = look;
          look();
        });
        out.push(pc.localDescription!.toJSON());
      }
      return out;
    },
    { links, perLink, offers },
  );
}

// One channel at the old and new message size, then whether more channels or connections would help.
for (const [links, perLink, chunk] of [
  [1, 1, 64 * 1024],
  [1, 1, 256 * 1024],
  [1, 4, 256 * 1024],
  [4, 1, 256 * 1024],
]) {
  test(`${links} connection(s), ${perLink} channel(s) each, ${chunk / 1024} KB messages`, async () => {
    const a = await person('edge', 'Eli');
    people.push(a);
    const b = await person('brave', 'Bea');
    people.push(b);
    const offers = await setUp(a.page, links, perLink);
    const answers = await setUp(b.page, links, perLink, offers);
    await a.page.evaluate(async (answers) => {
      const { raw } = window as unknown as W;
      await Promise.all(raw.pcs.map((pc, i) => pc.setRemoteDescription(answers[i])));
      await Promise.all(
        raw.channels.map(
          (ch) => new Promise((done) => (ch.readyState === 'open' ? done(0) : (ch.onopen = done))),
        ),
      );
    }, answers);

    const started = Date.now();
    await a.page.evaluate(
      async ({ total, chunk }) => {
        const { raw } = window as unknown as W;
        const bytes = new Uint8Array(chunk);
        let sent = 0;
        await Promise.all(
          raw.channels.map(async (ch) => {
            ch.bufferedAmountLowThreshold = 1024 * 1024;
            while (sent < total) {
              if (ch.bufferedAmount > 4 * 1024 * 1024)
                await new Promise((done) => (ch.onbufferedamountlow = done));
              sent += chunk;
              ch.send(bytes);
            }
          }),
        );
      },
      { total: TOTAL, chunk },
    );
    await b.page.waitForFunction((total) => (window as unknown as W).raw.got >= total, TOTAL, {
      timeout: 300_000,
      polling: 100,
    });
    const rate = TOTAL / MB / ((Date.now() - started) / 1000);
    console.log(
      `raw: ${links} connection(s) x ${perLink} channel(s), ${chunk / 1024} KB: ${rate.toFixed(1)} MB/s`,
    );
  });
}
