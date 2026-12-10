/**
 * The desktop app's connection test (Rust, `net/src/diagnose.rs`): whether UDP gets out over IPv4
 * and IPv6, the NAT type, and whether relays and Tor can be reached. It answers in words with no
 * address in them, so the text is safe to paste to whoever is helping. A web page can't open those
 * sockets, so in a browser `networkTest()` is null and the self-test leaves the section out.
 */
import { isTauri } from './desktop.ts';

/** Runs the test and returns its report as text. */
export type NetworkTest = () => Promise<string>;

export function networkTest(): NetworkTest | null {
  if (!isTauri()) return null;
  return async () => {
    const { invoke } = await import('@tauri-apps/api/core');
    return invoke<string>('connection_test');
  };
}
