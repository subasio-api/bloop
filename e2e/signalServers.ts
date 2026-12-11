// The local Nostr relay every browser test signals through beside the Worker (item 66). Playwright
// starts it (`playwright.config.ts`, which also tells the dev server about it with VITE_NOSTR_RELAYS):
// `node e2e/signalServers.ts <nostr port>`.
import { startNostrRelay } from './nostrRelay.ts';

const nostrPort = Number(process.argv[2]);
// Frames are not kept: this runs for the whole suite. Specs that read frames start their own.
const relay = await startNostrRelay({ port: nostrPort, keep: false });
console.log(`bloop e2e: Nostr relay ${relay.url}`);
