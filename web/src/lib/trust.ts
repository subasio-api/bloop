import type { Contact } from './contacts.ts';

/** Exchanges (transfers or messages) with someone before bloop suggests trusting them. */
export const SUGGEST_AFTER = 10;

/**
 * Trust decides the mode: an Untrusted contact only ever gets Private mode (Tor), a Trusted one
 * gets every path and can see your internet address. Pure, so the rules are tested without storage.
 */
export const isTrusted = (c: Pick<Contact, 'trusted'>) => c.trusted === true;

/** Trusting is one tap. Removing trust takes effect at once and does not bring the suggestion back. */
export function withTrust(c: Contact, trusted: boolean): Contact {
  return { ...c, trusted, suggestionDismissed: trusted ? c.suggestionDismissed : true };
}

export const withExchange = (c: Contact): Contact => ({ ...c, exchanges: (c.exchanges ?? 0) + 1 });

export const withSuggestionDismissed = (c: Contact): Contact => ({ ...c, suggestionDismissed: true });

/** After many exchanges, offer to trust someone. Only ever offered: nothing switches on its own. */
export function shouldSuggestTrust(c: Contact): boolean {
  return !isTrusted(c) && c.suggestionDismissed !== true && (c.exchanges ?? 0) >= SUGGEST_AFTER;
}
