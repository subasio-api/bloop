/** Does this chat message name you as `@name`? Ignores case; "@Sam" doesn't match "@Samantha". */
export function mentions(body: string, name: string): boolean {
  const who = name.trim();
  if (!who) return false;
  const escaped = who.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return new RegExp(`(^|[^\\p{L}\\p{N}])@${escaped}(?![\\p{L}\\p{N}])`, 'iu').test(body);
}
