/** The Nearby screen's state: the link as the app reports it, the offers from the other device, and how it ended. */
import type { LinkView, NearbyEvent } from '../../platform/nearby.ts';

export interface IncomingOffer {
  ticket: string;
  files: number;
  bytes: number;
  /** Set once accepted: the id the transfer's events carry. */
  id?: string;
}

export interface NearbyState {
  view: LinkView;
  offers: IncomingOffer[];
  /** Shown after the link ends. */
  ended?: string;
}

export const OFF: LinkView = { role: 'off', ssid: null, password: null, code: null, safety: null, previous: null };

export const initial = (view: LinkView = OFF): NearbyState => ({ view, offers: [] });

/** A new view from the app (start, join, end, status) keeps the offers only while the link stays open. */
export function withView(s: NearbyState, view: LinkView): NearbyState {
  return view.role === 'off' ? { ...s, view, offers: [] } : { ...s, view, ended: undefined };
}

export function onEvent(s: NearbyState, e: NearbyEvent): NearbyState {
  switch (e.kind) {
    case 'linked':
      return { ...s, view: { ...s.view, safety: e.safety }, ended: undefined };
    case 'offer':
      if (s.offers.some((o) => o.ticket === e.ticket)) return s;
      return { ...s, offers: [...s.offers, { ticket: e.ticket, files: e.files, bytes: e.bytes }] };
    case 'ended':
      return { view: OFF, offers: [], ended: endedText(s.view, e.error) };
  }
}

export const accepted = (s: NearbyState, ticket: string, id: string): NearbyState => ({
  ...s,
  offers: s.offers.map((o) => (o.ticket === ticket ? { ...o, id } : o)),
});

function endedText(view: LinkView, error: string | null): string {
  if (error) return `Nearby ended, but something went wrong: ${error}`;
  if (view.role === 'joined' && view.previous) return `Nearby ended. You’re back on ${view.previous}.`;
  return 'Nearby ended.';
}
