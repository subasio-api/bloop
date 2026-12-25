// The desktop history list with nothing to show, as after a missing or
// unreadable history.json. Mocked props only.
import { expect, test } from "@playwright/test";
import { renderToStaticMarkup } from "react-dom/server";
import { EMPTY_HISTORY, HistoryEmpty } from "../../ui/history-empty.tsx";

test("an empty history says so instead of showing a blank list", () => {
  const html = renderToStaticMarkup(HistoryEmpty({ count: 0 }) as any);
  expect(html).toContain(EMPTY_HISTORY);
  expect(html).toContain('data-empty="history"');
});

test("nothing is added once there are entries", () => {
  expect(HistoryEmpty({ count: 1 })).toBeNull();
  expect(HistoryEmpty({ count: 12 })).toBeNull();
});
