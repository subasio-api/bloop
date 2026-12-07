import { describe, expect, it } from 'vitest';
import { ConnectionLog, candidateKind, formatReport } from './connectionLog.ts';

describe('candidateKind', () => {
  it('tells hidden mDNS addresses from plain host addresses', () => {
    expect(candidateKind('candidate:1 1 udp 2113937151 3f2a-11.local 5000 typ host')).toBe(
      'mDNS/udp',
    );
    expect(candidateKind('candidate:1 1 UDP 2122 192.168.1.4 5000 typ host')).toBe('host/udp');
  });

  it('names server-reflexive and relay candidates', () => {
    expect(candidateKind('candidate:2 1 udp 1 203.0.113.9 5 typ srflx raddr 0.0.0.0')).toBe(
      'srflx/udp',
    );
    expect(candidateKind('candidate:3 1 tcp 1 203.0.113.9 5 typ relay')).toBe('relay/tcp');
  });
});

describe('ConnectionLog', () => {
  it('stamps each event with the time since the start and keeps only the latest', () => {
    let t = 1000;
    const log = new ConnectionLog(() => t);
    t = 2500;
    log.add('signaling open');
    expect(log.lines()).toEqual(['+1.5s signaling open']);
    for (let i = 0; i < 300; i++) log.add(`e${i}`);
    expect(log.lines()).toHaveLength(200);
    expect(log.lines().at(-1)).toContain('e299');
  });
});

describe('formatReport', () => {
  it('shows candidate counts, states and why the relay was not used', () => {
    const text = formatReport({
      browser: 'Test',
      page: 'http://localhost:5173',
      signaling: 'open',
      role: 'host',
      waiting: false,
      peers: [
        {
          id: 'abcd1234',
          state: 'connecting',
          initiator: true,
          held: false,
          pc: { connection: 'connecting', ice: 'checking', gathering: 'complete', dtls: 'new' },
          local: ['mDNS/udp', 'mDNS/udp'],
          remote: [],
          relay: 'not tried',
        },
      ],
      log: ['+0.1s signaling open'],
    });
    expect(text).toContain('local candidates: 2× mDNS/udp');
    expect(text).toContain('remote candidates: none');
    expect(text).toContain('ice checking');
    expect(text).toContain('relay: not tried');
    expect(text).toContain('+0.1s signaling open');
  });
});
