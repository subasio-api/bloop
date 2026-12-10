// The local Nostr relay and WebSocket tracker every browser test signals through beside the Worker
// (item 66). Playwright starts it (`playwright.config.ts`, which also tells the dev server about it
// with VITE_NOSTR_RELAYS and VITE_TRACKERS): `node e2e/signalServers.ts <nostr port> <tracker port>`.
import { startNostrRelay } from './nostrRelay.ts';
import { startTracker } from './trackerServer.ts';

const [nostrPort, trackerPort] = process.argv.slice(2).map(Number);
// Frames are not kept: these run for the whole suite. Specs that read frames start their own.
const relay = await startNostrRelay({ port: nostrPort, keep: false });
const tracker = await startTracker({ port: trackerPort, keep: false });
console.log(`bloop e2e: Nostr relay ${relay.url}, tracker ${tracker.url}`);
