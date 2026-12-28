// Approving a command: what is signed is built here from the card that is
// shown, never from words the computer chose for it.
//
// On a page with a name, such as subasio-api.github.io, the phone signs with a
// passkey and asks for a face, a fingerprint or a passcode. A page served by a
// computer at home has no name a passkey could belong to, so there it is a
// key that the browser keeps and never gives out. A page without https gets
// neither, even on the computer itself, where browsers are less strict.
import { REACH_DB } from "./keys";

export type Card = {
  host: string;
  peer: string;
  lease: string;
  nonce: string;
  made_at: number;
  expires_at: number;
  program: string;
  program_hash: string;
  args: string[];
  cwd: string;
};
/** One press, or a press and typed text, that an agent at the computer asks for:
    `TouchCard` in crates/reach-policy. */
export type TouchCard = {
  host: string;
  peer: string;
  lease: string;
  nonce: string;
  made_at: number;
  expires_at: number;
  touch: {
    window: number;
    app: string;
    title: string;
    role: string;
    name: string;
    /** Where in the window, from 0 to 65535. */
    at: [number, number];
    act: "press" | "write";
    text: string;
  };
};
/** That it is the person, for a while or for one terminal: `OpenCard` in
    crates/reach-policy. */
export type OpenCard = {
  host: string;
  peer: string;
  lease: string;
  nonce: string;
  made_at: number;
  expires_at: number;
  opens: "session" | "terminal";
};
type AnyCard = Card | TouchCard | OpenCard;
export type Way = "passkey" | "web-crypto";
/** What the computer is told, and the phone keeps. The secret half is not here. */
export type Key = { kind: Way; id: string; point: string; origin: string };

export const INSECURE =
  "Approving needs the secure page. Open Bloop from https://subasio-api.github.io/bloop/ and try again.";
export const NO_PASSKEY =
  "This phone can’t make a passkey here. Turn on a screen lock, or try another browser.";

const privateAddress = (host: string) => {
  const n = host.split(".").map(Number);
  if (!/^\d+\.\d+\.\d+\.\d+$/.test(host) || n.some((x) => x > 255))
    return false;
  return (
    n[0] === 10 ||
    n[0] === 127 ||
    (n[0] === 172 && n[1] >= 16 && n[1] < 32) ||
    (n[0] === 192 && n[1] === 168) ||
    (n[0] === 169 && n[1] === 254)
  );
};
/** How this page can sign, or nothing if it may not. */
export function wayOf(at: {
  protocol: string;
  hostname: string;
}): Way | undefined {
  if (at.protocol !== "https:") return undefined;
  if (at.hostname.endsWith(".local") || privateAddress(at.hostname))
    return "web-crypto";
  // Any other bare address, or a name without a dot, has no way at all.
  return /^[\d.]+$|^\[/.test(at.hostname) || !at.hostname.includes(".")
    ? undefined
    : "passkey";
}

const hex = (text: string, bytes: number) => {
  if (text.length !== bytes * 2 || !/^[0-9a-f]*$/.test(text))
    throw new Error("Not a card");
  return Uint8Array.from({ length: bytes }, (_, i) =>
    parseInt(text.slice(2 * i, 2 * i + 2), 16),
  );
};
export const base64url = (bytes: ArrayBuffer | Uint8Array) =>
  btoa(
    Array.from(new Uint8Array(bytes as ArrayBuffer), (b) =>
      String.fromCharCode(b),
    ).join(""),
  )
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
const unbase64url = (text: string) =>
  Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) =>
    c.charCodeAt(0),
  );

/** A card, if it is one: every field, nothing more, each of its own kind. */
export function readCard(x: unknown): Card | undefined {
  const c = x as Card;
  if (!c || typeof c !== "object") return undefined;
  const words = [
    "host",
    "peer",
    "lease",
    "nonce",
    "program",
    "program_hash",
    "cwd",
  ];
  const all = [...words, "made_at", "expires_at", "args"].sort();
  const o = c as unknown as Record<string, unknown>;
  const good =
    Object.keys(o).sort().join() === all.join() &&
    words.every((k) => typeof o[k] === "string") &&
    [c.made_at, c.expires_at].every((n) => Number.isSafeInteger(n) && n >= 0) &&
    Array.isArray(c.args) &&
    c.args.every((a) => typeof a === "string");
  return good ? c : undefined;
}

/** The same for one that opens something. */
export function readOpenCard(x: unknown): OpenCard | undefined {
  const c = x as OpenCard;
  if (!c || typeof c !== "object") return undefined;
  const ids = ["host", "nonce", "lease", "peer"] as const;
  const good =
    Object.keys(c).sort().join() ===
      [...ids, "made_at", "expires_at", "opens"].sort().join() &&
    ids.every((k) => typeof c[k] === "string") &&
    [c.made_at, c.expires_at].every((n) => Number.isSafeInteger(n) && n >= 0) &&
    ["session", "terminal"].includes(c.opens);
  return good ? c : undefined;
}

/** The same for a touch. */
export function readTouchCard(x: unknown): TouchCard | undefined {
  const c = x as TouchCard;
  const t = c?.touch;
  if (!t || typeof t !== "object") return undefined;
  const has = (o: object, names: string[]) =>
    Object.keys(o).sort().join() === [...names].sort().join();
  const words = (o: object, names: string[]) =>
    names.every((n) => typeof (o as Record<string, unknown>)[n] === "string");
  const whole = (n: unknown, most: number) =>
    Number.isSafeInteger(n) && (n as number) >= 0 && (n as number) <= most;
  const ids = ["host", "peer", "lease", "nonce"];
  const says = ["app", "title", "role", "name", "text"];
  const good =
    has(c, [...ids, "made_at", "expires_at", "touch"]) &&
    words(c, ids) &&
    [c.made_at, c.expires_at].every((n) => whole(n, Number.MAX_SAFE_INTEGER)) &&
    has(t, [...says, "window", "at", "act"]) &&
    words(t, says) &&
    whole(t.window, 0xffffffff) &&
    Array.isArray(t.at) &&
    t.at.length === 2 &&
    t.at.every((n) => whole(n, 65535)) &&
    (t.act === "press" ? t.text === "" : t.act === "write" && t.text !== "");
  return good ? c : undefined;
}

/** The bytes that stand for this card, as `signing_bytes` in crates/reach-policy
    makes them. The kinds begin differently, so one is never the other. */
export function signingBytes(c: AnyCard): Uint8Array<ArrayBuffer> {
  const parts: Uint8Array[] = [
    new TextEncoder().encode(
      "touch" in c
        ? "bloop/reach/touch/1\n"
        : "opens" in c
          ? "bloop/reach/open/1\n"
          : "bloop/reach/card/1\n",
    ),
  ];
  const number = (n: number, size: 4 | 8) => {
    const b = new DataView(new ArrayBuffer(8));
    b.setBigUint64(0, BigInt(n));
    parts.push(new Uint8Array(b.buffer, 8 - size));
  };
  const text = (t: string) => {
    const bytes = new TextEncoder().encode(t);
    number(bytes.length, 4);
    parts.push(bytes);
  };
  parts.push(
    hex(c.host, 32),
    hex(c.peer, 32),
    hex(c.lease, 16),
    hex(c.nonce, 32),
  );
  number(c.made_at, 8);
  number(c.expires_at, 8);
  if ("opens" in c) {
    text(c.opens);
    return join(parts);
  }
  if ("touch" in c) {
    const t = c.touch;
    number(t.window, 4);
    [t.app, t.title, t.role, t.name].forEach(text);
    t.at.forEach((n) => number(n, 4));
    text(t.act);
    text(t.text);
    return join(parts);
  }
  text(c.program);
  parts.push(hex(c.program_hash, 32));
  number(c.args.length, 4);
  c.args.forEach(text);
  text(c.cwd);
  return join(parts);
}
function join(parts: Uint8Array[]) {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}
/** What a WebCrypto key signs: the page as well as the card. */
export function webCryptoBytes(c: AnyCard, origin: string) {
  const page = new TextEncoder().encode(origin);
  const size = new Uint8Array(4);
  new DataView(size.buffer).setUint32(0, page.length);
  const first = new TextEncoder().encode("bloop/reach/webcrypto/1\n");
  return join([first, size, page, signingBytes(c)]);
}
/** A word of the card in quotes, with anything that is not plain ASCII spelled
    out, so that no letter can pass for another. */
export const spelled = (text: string) =>
  `"${[...text]
    .map((c) =>
      c === '"' || c === "\\"
        ? `\\${c}`
        : c >= " " && c <= "~"
          ? c
          : `\\u{${c.codePointAt(0)!.toString(16)}}`,
    )
    .join("")}"`;

const HOW = { name: "ECDSA", namedCurve: "P-256" } as const;
/** The browser's own store for the key pair. Made with the first such key. */
async function shelf<T>(f: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await new Promise<IDBDatabase>((ok, no) => {
    const r = indexedDB.open(REACH_DB, 1);
    r.onupgradeneeded = () => r.result.createObjectStore("keys");
    r.onsuccess = () => ok(r.result);
    r.onerror = () => no(r.error);
  });
  try {
    return await new Promise<T>((ok, no) => {
      const t = db.transaction("keys", "readwrite");
      const r = f(t.objectStore("keys"));
      t.oncomplete = () => ok(r.result);
      t.onerror = t.onabort = () => no(t.error);
    });
  } finally {
    db.close();
  }
}
export const forgetKeys = () =>
  new Promise<void>((ok) => {
    const r = indexedDB.deleteDatabase(REACH_DB);
    r.onsuccess = r.onerror = r.onblocked = () => ok();
  });

/** Makes the key this phone approves with. A passkey asks the person, so call
    it from their tap. Rejects with a sentence for them. */
export async function makeKey(): Promise<Key> {
  const way = wayOf(location);
  const origin = location.origin;
  if (!way) throw new Error(INSECURE);
  const random = (n: number) => crypto.getRandomValues(new Uint8Array(n));
  if (way === "web-crypto") {
    // `false`: not even this page can read the secret half.
    const pair = await crypto.subtle.generateKey(HOW, false, [
      "sign",
      "verify",
    ]);
    const id = base64url(random(16));
    await shelf((s) => s.put(pair.privateKey, id));
    const point = await crypto.subtle.exportKey("raw", pair.publicKey);
    return { kind: way, id, point: base64url(point), origin };
  }
  let made: Credential | null;
  try {
    made = await navigator.credentials.create({
      publicKey: {
        rp: { id: location.hostname, name: "Bloop" },
        user: {
          id: random(16),
          name: "Bloop approvals",
          displayName: "Bloop approvals",
        },
        challenge: random(32),
        pubKeyCredParams: [{ type: "public-key", alg: -7 }],
        authenticatorSelection: {
          userVerification: "required",
          residentKey: "discouraged",
        },
        attestation: "none",
      },
    });
  } catch (e) {
    throw new Error(
      stopped(e)
        ? "Nothing was set up. Try again when you are ready."
        : NO_PASSKEY,
    );
  }
  const c = made as PublicKeyCredential | null;
  const answer = c?.response as AuthenticatorAttestationResponse | undefined;
  const spki = new Uint8Array(answer?.getPublicKey?.() ?? []);
  // A P-256 key in this form always ends with its 65-byte point.
  const point = spki.slice(-65);
  if (
    !c ||
    answer?.getPublicKeyAlgorithm() !== -7 ||
    spki.length !== 91 ||
    point[0] !== 4
  )
    throw new Error(NO_PASSKEY);
  return { kind: way, id: base64url(c.rawId), point: base64url(point), origin };
}
const stopped = (e: unknown) =>
  ["NotAllowedError", "AbortError"].includes((e as DOMException)?.name);

/** Signs exactly this card. A passkey asks the person, so call it from their
    tap. Rejects with a sentence for them. */
export async function approve(card: AnyCard, key: Key): Promise<object> {
  if (wayOf(location) !== key.kind || location.origin !== key.origin)
    throw new Error(INSECURE);
  if (key.kind === "web-crypto") {
    const secret = await shelf<CryptoKey | undefined>((s) => s.get(key.id));
    if (!secret)
      throw new Error("This phone lost its key. Set up approving again.");
    const signature = await crypto.subtle.sign(
      { name: "ECDSA", hash: "SHA-256" },
      secret,
      webCryptoBytes(card, key.origin),
    );
    return {
      kind: key.kind,
      id: key.id,
      origin: key.origin,
      signature: base64url(signature),
    };
  }
  const challenge = await crypto.subtle.digest("SHA-256", signingBytes(card));
  let got: Credential | null;
  try {
    got = await navigator.credentials.get({
      publicKey: {
        challenge,
        rpId: location.hostname,
        allowCredentials: [{ type: "public-key", id: unbase64url(key.id) }],
        userVerification: "required",
      },
    });
  } catch {
    throw new Error(
      "It was not approved, so nothing happened. Try again if you meant to.",
    );
  }
  const c = got as PublicKeyCredential;
  const r = c.response as AuthenticatorAssertionResponse;
  return {
    kind: key.kind,
    id: base64url(c.rawId),
    client_data: base64url(r.clientDataJSON),
    authenticator_data: base64url(r.authenticatorData),
    signature: base64url(r.signature),
  };
}
