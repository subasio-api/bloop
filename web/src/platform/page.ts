// Where the page lives. A copy opened from disk (`file:`) can't move to a new path, so there the route
// travels in the URL's hash (`index.html#/r/1234#password`) and the page's origin is not a real one.

const onDisk = () => location.protocol === 'file:';

/** The route's path and secret part (`#password`), wherever the page is served from. */
export function pageLocation(): { pathname: string; hash: string } {
  if (!onDisk()) return { pathname: location.pathname, hash: location.hash };
  const route = location.hash.slice(1);
  const secret = route.indexOf('#');
  if (secret < 0) return { pathname: route || '/', hash: '' };
  return { pathname: route.slice(0, secret) || '/', hash: route.slice(secret) };
}

/** What to give `history.pushState` to reach `path` (which may end in `#secret`). */
export const pageUrl = (path: string) => (onDisk() ? `#${path}` : path);

/** The start of a link to a room. A page on disk has no address others can open, so its links only carry the code. */
export const pageOrigin = () => (onDisk() ? 'bloop://' : location.origin);
