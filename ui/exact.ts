/** Letters that hide, turn others around or pass for something else are spelled
    out, so that what is shown is what runs. */
export const exact = (text: string) =>
  text.replace(
    // eslint-disable-next-line no-control-regex
    /[\0-\x08\x0b-\x1f\x7f-\xa0\xad\u034f\u061c\u115f\u1160\u17b4\u17b5\u180b-\u180f\u2000-\u200f\u2028-\u202f\u205f-\u206f\u3000\u3164\ufe00-\ufe0f\ufeff\uffa0]/g,
    (c) => `\\u{${c.codePointAt(0)!.toString(16)}}`,
  );
