// What typed words are shown as. No window is needed for it.
import { expect, test } from "@playwright/test";
import { blocks, called, onlyEmoji, pieces, plain } from "../../ui/rich";

test("marks people know are shown, and everything else stays as typed", () => {
  expect(pieces("a **b _c_** `d*e*` ~~f~~")).toEqual([
    "a ",
    { is: "bold", in: ["b ", { is: "italic", in: ["c"] }] },
    " ",
    { is: "code", text: "d*e*" },
    " ",
    { is: "strike", in: ["f"] },
  ]);
  for (const plain of [
    "2 * 3 * 4",
    "a_file_name.txt",
    "snake_case and other_case",
    "** not bold **",
    "5*4*3",
    "<b>no</b>",
    "* one\n* two",
  ])
    expect(pieces(plain), plain).toEqual([plain]);
});

test("a link ends where the address does, and is never dressed up", () => {
  const to = (text: string) =>
    pieces(text).flatMap((p) =>
      typeof p === "object" && p.is === "link" ? [p.text] : [],
    );
  expect(to("(see https://a.example/x_(y)).")).toEqual([
    "https://a.example/x_(y)",
  ]);
  expect(to("https://a.example/?q=1&b=_c_, and http://b.example")).toEqual([
    "https://a.example/?q=1&b=_c_",
    "http://b.example",
  ]);
  for (const no of [
    "javascript:alert(1)",
    "https://bank.example@evil.example/",
    "file:///etc/passwd",
    "https://",
  ])
    expect(to(no), no).toEqual([]);
});

test("code and quotes stand apart", () => {
  expect(blocks("Try\n```sh\nls -l *.txt\n```\nthen\n> he said\nyes")).toEqual([
    { is: "words", in: ["Try\n"] },
    { is: "code", text: "ls -l *.txt" },
    { is: "words", in: ["then"] },
    { is: "quote", in: ["he said"] },
    { is: "words", in: ["yes"] },
  ]);
});

test("only a few emoji alone are shown large", () => {
  for (const yes of ["🎉", "👍🏽", "❤️ 😂", "🇫🇷", "👩‍💻"])
    expect(onlyEmoji(yes), yes).toBe(true);
  for (const no of ["", "ok 👍", "1", "#", "🎉🎉🎉🎉"])
    expect(onlyEmoji(no), no).toBe(false);
});

test("only a whole name after @ calls somebody", () => {
  const names = ["Ann Lee", "Ann", "everyone"];
  const who = (text: string) =>
    called(pieces(text), names).flatMap((p) =>
      typeof p === "object" && p.is === "call" ? [p.text] : [],
    );
  expect(who("@ann lee, @Ann and @everyone!")).toEqual([
    "@ann lee",
    "@Ann",
    "@everyone",
  ]);
  expect(who("mail@ann.example @Anna `@Ann` @nobody")).toEqual([]);
  expect(called(pieces("**hi @Ann**"), names)).toEqual([
    { is: "bold", in: ["hi ", { is: "call", text: "@Ann" }] },
  ]);
});

test("a preview has the words without their marks", () => {
  expect(plain("Hi, **a _b_**\n> `c`\n```\nd\n```")).toBe("Hi, a b c d");
  expect(plain("2 * 3 * 4")).toBe("2 * 3 * 4");
});
