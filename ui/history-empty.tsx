/** What the open history list says when it has nothing to list. A history
 * file that was missing or unreadable loads as empty, so it reads the same. */
export const EMPTY_HISTORY = "Nothing sent or received yet.";

export function HistoryEmpty({ count }: { count: number }) {
  if (count > 0) return null;
  return (
    <p className="empty" data-empty="history" role="status">
      {EMPTY_HISTORY}
    </p>
  );
}
