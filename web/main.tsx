import {
  Fragment,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  Activity,
  ArrowDownToLine,
  ArrowUpFromLine,
  Check,
  File as FileIcon,
  Laptop,
  MessageSquare,
  Pencil,
  Plus,
  X,
  Phone,
} from "lucide-react";
import {
  Bloop,
  files,
  forget,
  type Change,
  type Device,
  type Opener,
} from "./bloop";
import { Request } from "./request";
import {
  admitReadable,
  confirmRemove,
  count,
  deliver,
  discarded,
  ending,
  label,
  merge,
  over,
  picked,
  retryable,
  safety,
  size,
  status,
  tap,
  tidy,
  waiting as unsaved,
} from "./flow";
import {
  again,
  describe,
  lastSeen,
  load,
  presence,
  record,
  removed,
  summary,
  title,
  routeOf,
  routeWords,
  when,
  without,
  type Past,
} from "./history";
import { relayNotice } from "./home";
import { HISTORY_KEY } from "./keys";
import { smallPicture } from "./picture";
import { MessageSettings, Thread } from "./talk-view";
import { CallPage, InteractSettings } from "./call-page";
import { PulseView, ReachSettings } from "./pulse-view";
import type { Shown } from "./messages";
import { overText, unknownText } from "../ui/message-rules";
import { slowPhoneHint } from "../ui/route";
import { standing } from "./people";
import {
  MAX_RELAY_ADDRESS,
  PHONE_RELAY_HELP,
  relayProblem,
  relayToSave,
} from "./relay";
import {
  forgetReplies,
  hear,
  isTransfer,
  NoteBox,
  QuickNotes,
  ReplyBox,
  said,
  watch,
  type Heard,
} from "./reply";
import "./app.css";

type Transfer = Change & {
  title: string;
  sending: boolean;
  device: string;
  speed?: number;
  sample?: [number, number];
  /** What a sent transfer was made of, kept in memory so Retry can repeat it. */
  again?: { to: Device; files: File[]; message: string };
};
/** Whether the screen is being kept awake: held, or only asked of the person. */
type Screen = "off" | "on" | "manual";

/** The files of recent sends, for "Send again" during this visit only. They
    are the picker's own references, never copied or stored; the list of
    recent transfers outlives them, and then asks for the files again. */
const held = new Map<string, File[]>();
function readHistory(): Past[] {
  try {
    return load(JSON.parse(localStorage.getItem(HISTORY_KEY) ?? "[]"));
  } catch {
    return [];
  }
}

const apple =
  /iPhone|iPad|iPod/.test(navigator.userAgent) ||
  (/Mac/.test(navigator.userAgent) && navigator.maxTouchPoints > 1);
const installed =
  matchMedia("(display-mode: standalone)").matches ||
  (navigator as { standalone?: boolean }).standalone === true;
const phoneName = /iPad/.test(navigator.userAgent)
  ? "iPad"
  : apple
    ? "iPhone"
    : /Android/.test(navigator.userAgent)
      ? "Android phone"
      : "Browser";

/** True while the browser reports no network at all. Wi-Fi without internet
    still reads as online, so this only names a phone that is truly cut off. */
function useOnline() {
  const [online, setOnline] = useState(navigator.onLine);
  useEffect(() => {
    const on = () => setOnline(true);
    const off = () => setOnline(false);
    window.addEventListener("online", on);
    window.addEventListener("offline", off);
    return () => {
      window.removeEventListener("online", on);
      window.removeEventListener("offline", off);
    };
  }, []);
  return online;
}

/** A calm notice, shown only while there is no network. Nothing is blocked:
    the person can still look, and transfers pick up when the network is back. */
function Offline() {
  if (useOnline()) return null;
  return (
    <p className="hint" role="status" data-offline>
      This phone is offline. Join Wi-Fi or turn on mobile data to connect.
    </p>
  );
}

/** A calm line when this phone could not use the owner's relay and waits on
    the public one instead (see `relayNotice`). Hidden while offline, where the
    offline notice says more. Nothing is blocked. */
function RelayNotice({ home }: { home?: string }) {
  const online = useOnline();
  const text = relayNotice(home);
  if (!online || !text) return null;
  return (
    <p className="hint" role="status" data-relay>
      {text}
    </p>
  );
}

/** The phone's one place to type the personal relay, folded away at the end
    of the page: most people never need it. The same rules and words as the
    desktop's Settings → Relay. Saving starts the engine again on the new
    relay; it is refused while files are moving or a request waits. */
function RelaySettings({ bloop }: { bloop: Bloop }) {
  const chosen = bloop.relay();
  const [text, setText] = useState(chosen);
  const [saving, setSaving] = useState(false);
  /** How the last save ended: words to show, and whether it was refused. */
  const [result, setResult] = useState<{ text: string; bad: boolean }>();
  const problem = relayProblem(text);
  const next = relayToSave(text, chosen);
  async function save(value: string) {
    setSaving(true);
    setResult(undefined);
    try {
      const said = await bloop.setRelay(value);
      setText(bloop.relay());
      if (said) setResult({ text: said, bad: false });
    } catch (e) {
      setResult({
        text: (e as Error)?.message || "That relay could not be saved.",
        bad: true,
      });
    } finally {
      setSaving(false);
    }
  }
  return (
    <details className="settings" data-relay-settings>
      <summary>Your relay{chosen ? ` · ${hostOf(chosen)}` : ""}</summary>
      <form
        className="panel"
        onSubmit={(e) => {
          e.preventDefault();
          if (next !== null && !saving) void save(next);
        }}
      >
        <label className="field">
          Relay address
          <input
            type="url"
            name="relay"
            aria-invalid={problem ? true : undefined}
            aria-describedby="relay-help"
            inputMode="url"
            autoCapitalize="none"
            autoCorrect="off"
            autoComplete="off"
            spellCheck={false}
            maxLength={MAX_RELAY_ADDRESS + 1}
            placeholder="https://relay.example.org"
            value={text}
            onChange={(e) => {
              setText(e.target.value);
              setResult(undefined);
            }}
          />
        </label>
        <small id="relay-help" role={problem ? "alert" : undefined}>
          {problem || PHONE_RELAY_HELP}
        </small>
        {result && (
          <p
            className={result.bad ? "bad" : "ok"}
            role={result.bad ? "alert" : "status"}
            data-relay-result
          >
            {result.text}
          </p>
        )}
        <div className={chosen ? "pair" : undefined}>
          {chosen && (
            <button type="button" disabled={saving} onClick={() => void save("")}>
              Clear
            </button>
          )}
          <button
            type="submit"
            className={chosen ? "primary" : "primary big"}
            disabled={next === null || saving}
          >
            {saving ? "Saving…" : "Save relay"}
          </button>
        </div>
      </form>
    </details>
  );
}
/** Only the host name, for the folded summary; the full address is inside. */
function hostOf(address: string) {
  try {
    return new URL(address).hostname;
  } catch {
    return address;
  }
}

function App({
  bloop,
  transfers,
  screen,
  past,
  act,
}: {
  bloop: Bloop;
  transfers: Transfer[];
  screen: Screen;
  past: Past[];
  act: {
    add(t: Transfer): void;
    remove(id: string): void;
    disconnect(id: string): void;
    clear(): void;
  };
}) {
  const online = useOnline();
  // Replies and notes from a computer show as they arrive.
  const [, redraw] = useState(0);
  useEffect(() => watch(() => redraw((n) => n + 1)), []);
  const [connecting, setConnecting] = useState(false);
  const [staged, setStaged] = useState<File[]>([]);
  const [message, setMessage] = useState("");
  /** Why some chosen files were not added, until the next choice. */
  const [notice, setNotice] = useState("");
  const [writing, setWriting] = useState(false);
  const [draft, setDraft] = useState("");
  const [renaming, setRenaming] = useState<{ id: string; value: string }>();
  /** The id of the computer whose Disconnect is waiting for a second tap. */
  const [disconnecting, setDisconnecting] = useState<string>();
  /** The id of the computer whose quick note form is open. */
  const [noting, setNoting] = useState<string>();
  /** The computer whose messages are open. */
  const [talking, setTalking] = useState<string>();
  const talk = bloop.talk;
  /** The computer whose Reach page is open. */
  const [reaching, setReaching] = useState<string>();
  /** The computer that is being called. */
  const [calling, setCalling] = useState<string>();
  /** Files sent from messages that no computer was offered yet, with what was
      written with them. The message follows once the offer arrived, so it never
      names files the computer knows nothing of. A retry keeps the same list. */
  const intents = useRef(
    new Map<
      File[],
      { text: string; re?: string; picture: Promise<Uint8Array | undefined> }
    >(),
  );
  useEffect(() => {
    for (const [files, intent] of intents.current) {
      const t = transfers.find((t) => t.again?.files === files);
      if (t && !t.transfer) continue;
      intents.current.delete(files);
      if (!t || !talk) continue;
      const { transfer, total = 0 } = t;
      const about = {
        transfer: transfer!,
        name: files[0].name,
        count: files.length,
        total,
      };
      void intent.picture
        .then((picture) =>
          talk.attach(t.again!.to.id, about, intent, picture),
        )
        .catch(() =>
          setNotice("The files are on their way, but not in your messages."),
        );
    }
  }, [transfers, talk]);
  const picker = useRef<HTMLInputElement>(null);
  /** The computer tapped before any files were chosen, if any. Set on every
      opening of the picker, so a dismissed picker leaves nothing behind. */
  const tapped = useRef<Device | undefined>(undefined);
  const { devices } = bloop;
  const saved = devices.map((d) => d.id);
  /** What is on screen now, for work that waited meanwhile. */
  const onScreen = useRef({ staged, message, saved });
  onScreen.current = { staged, message, saved };
  const choose = (to?: Device) => {
    tapped.current = to;
    picker.current!.click();
  };
  const nameOf = (id?: string) =>
    devices.find((d) => d.id === id)?.name ?? "Your computer";

  // Paste photos, files or text from the clipboard straight into the send
  // list. Typing in a field keeps its normal paste.
  const pairing = !devices.length || connecting;
  useEffect(() => {
    if (pairing) return;
    const paste = (e: ClipboardEvent) => {
      if (
        e.target instanceof HTMLInputElement ||
        e.target instanceof HTMLTextAreaElement
      )
        return;
      const pasted = [...(e.clipboardData?.files ?? [])];
      const text = e.clipboardData?.getData("text/plain").trim();
      if (!pasted.length && text)
        pasted.push(new File([text], "Note.txt", { type: "text/plain" }));
      if (!pasted.length) return;
      e.preventDefault();
      setStaged((s) => [...s, ...pasted]);
    };
    document.addEventListener("paste", paste);
    return () => document.removeEventListener("paste", paste);
  }, [pairing]);

  // Back from the messages, the keyboard is at the button that opened them.
  const left = useRef<string>(undefined);
  useEffect(() => {
    if (talking) left.current = talking;
    else if (left.current)
      document
        .querySelector<HTMLElement>(`[data-talk="${left.current}"]`)
        ?.focus();
  }, [talking]);

  if (!devices.length || connecting)
    return (
      <Connect
        bloop={bloop}
        cancel={devices.length ? () => setConnecting(false) : undefined}
        done={() => setConnecting(false)}
      />
    );
  function start(to: Device, list: File[], note: string) {
    const id = `out-${crypto.randomUUID()}`;
    setNotice("");
    act.add({
      id,
      state: "Preparing",
      title: label(list.map((f) => f.name)),
      total: list.reduce((n, f) => n + f.size, 0),
      sending: true,
      device: to.name,
      again: { to, files: list, message: note },
    });
    bloop.send(id, to, list, note);
  }
  function send(to: Device) {
    start(to, staged, message);
    setStaged([]);
    setMessage("");
  }
  function pressed(d: Device) {
    if (tap(staged.length) === "send") send(d);
    else choose(d);
  }
  /** "Send again": the same files to the same computer, with whatever message
      is typed now. Files this visit no longer holds are asked for again, and
      then go straight to that computer. */
  function redo(p: Past) {
    const to = devices.find((d) => d.id === p.device);
    if (!to) return;
    const list = held.get(p.id);
    if (!list) return choose(to);
    start(to, list, message);
    setMessage("");
  }
  /** One transfer, wherever it is shown. */
  const row = (t: Transfer, reply?: ReactNode, m?: Shown) => (
    <Row
      key={t.id}
      t={t}
      bloop={bloop}
      remove={() => act.remove(t.id)}
      reply={reply}
      retry={
        retryable(t, saved)
          ? () => {
              const a = t.again!;
              act.remove(t.id);
              // From a message it goes as a new one: it is a new transfer.
              if (m)
                intents.current.set(a.files, {
                  text: m.text,
                  picture: smallPicture(a.files),
                });
              start(a.to, a.files, a.message);
            }
          : undefined
      }
    />
  );
  const request = (t: Transfer, reply?: ReactNode) => (
    <Request
      key={t.id}
      t={t}
      from={nameOf(t.from)}
      accept={(id, only) => bloop.accept(id, only)}
      decline={(id) => bloop.decline(id)}
      reply={reply}
      choose
    />
  );
  const reached = bloop.reach && devices.find((d) => d.id === reaching);
  if (reached)
    return (
      <PulseView
        key={reached.id}
        engine={bloop.asker}
        device={reached}
        back={() => setReaching(undefined)}
      />
    );
  const called = bloop.interact && devices.find((d) => d.id === calling);
  if (called)
    return (
      <CallPage
        key={called.id}
        bloop={bloop}
        device={called}
        back={() => setCalling(undefined)}
        send={(files) => start(called, files, "")}
        above={transfers
          .filter((t) => t.state === "Request")
          .map((t) => request(t))}
      />
    );
  const partner = talk && devices.find((d) => d.id === talking);
  if (talk && partner && talk.may(partner.id)) {
    const { id, name } = partner;
    const all = talk.store.list(id);
    const belongs = (t: Transfer, m: Shown) =>
      t.transfer === m.files?.transfer &&
      t.sending === m.mine &&
      (t.sending ? t.again?.to.id : t.from) === id;
    return (
      <Thread
        key={id}
        bloop={bloop}
        talk={talk}
        device={partner}
        back={() => setTalking(undefined)}
        above={transfers
          .filter(
            (t) =>
              t.state === "Request" && !all.some((m) => m.files && belongs(t, m)),
          )
          .map((t) => request(t))}
        files={(m) => {
          const t = transfers.find((t) => belongs(t, m));
          // The words are the message's already.
          if (t?.state === "Request") return request({ ...t, message: "" });
          if (t) return row(t, undefined, m);
          const f = m.files!;
          const p = past.find(
            (p) =>
              p.re === f.transfer && p.device === id && p.sending === m.mine,
          );
          return (
            <>
              <div className="line">
                <FileIcon aria-hidden />
                <span className="grow">
                  <strong className="clip">{f.name}</strong>
                  <small>
                    {f.count > 1 && `${count(f.count)} · `}
                    {size(f.total)}
                  </small>
                </span>
              </div>
              <small>
                {p
                  ? p.sending
                    ? overText(
                        { ...p, error: "", failed: 0, held: false } as never,
                        name,
                      )
                    : "Received"
                  : m.mine
                    ? unknownText(m.to, name, Date.now())
                    : f.here
                      ? "Not here yet, or no longer listed"
                      : "Sent to another device"}
              </small>
            </>
          );
        }}
        pending={transfers
          .filter((t) => t.again && intents.current.has(t.again.files))
          .filter((t) => t.again!.to.id === id)
          .map((t) => row(t))}
        sendFiles={(files, text, re) => {
          intents.current.set(files, { text, re, picture: smallPicture(files) });
          start(partner, files, text);
        }}
      />
    );
  }
  // The live list already shows what is on it.
  const live = new Set(transfers.map((t) => t.id));
  const recent = past.filter((p) => !live.has(p.id));
  const now = Date.now();
  /** Replies go to computers still saved, about transfers the engine named. */
  const canReply = (p: Past) => isTransfer(p.re) && saved.includes(p.device);
  return (
    <main>
      <h1>Bloop</h1>
      <Offline />
      <RelayNotice home={bloop.home()} />
      <QuickNotes nameOf={nameOf} />
      {transfers
        .filter((t) => t.state === "Request")
        .map((t) =>
          request(
            t,
            t.from && saved.includes(t.from) && isTransfer(t.transfer) && (
              <ReplyBox
                to={nameOf(t.from)}
                device={t.from}
                re={t.transfer}
                send={(text) => bloop.reply(t.from!, t.transfer!, text)}
              />
            ),
          ),
        )}

      <input
        ref={picker}
        type="file"
        multiple
        hidden
        onChange={async (e) => {
          const chosen = [...(e.target.files ?? [])];
          const target = tapped.current;
          tapped.current = undefined;
          e.target.value = "";
          const got = await admitReadable(chosen);
          // A dismissed picker leaves any earlier notice alone.
          if (chosen.length) setNotice(got.notice);
          // Checking takes a while for photos still in iCloud. Files sent or
          // removed meanwhile must not come back.
          const { staged, message, saved } = onScreen.current;
          const next = picked(staged, got.files, target, saved);
          if (next.send) {
            start(next.send.to, next.send.files, message);
            setMessage("");
          }
          setStaged(next.staged);
        }}
      />
      {notice && (
        <p className="hint" role="status" data-notice>
          {notice}
        </p>
      )}
      {writing ? (
        <section className="panel">
          <textarea
            value={draft}
            rows={4}
            maxLength={100000}
            autoFocus
            aria-label="Text to send"
            placeholder="Type or paste text"
            onChange={(e) => setDraft(e.target.value)}
          />
          <div className="pair">
            <button
              onClick={() => {
                setWriting(false);
                setDraft("");
              }}
            >
              Cancel
            </button>
            <button
              className="primary"
              disabled={!draft.trim()}
              onClick={() => {
                setStaged((s) => [
                  ...s,
                  new File([draft.trim()], "Note.txt", { type: "text/plain" }),
                ]);
                setWriting(false);
                setDraft("");
              }}
            >
              Add text
            </button>
          </div>
        </section>
      ) : staged.length === 0 ? (
        <>
          <button className="primary big" onClick={() => choose()}>
            <ArrowUpFromLine /> Choose photos or files
          </button>
          <button className="quiet" onClick={() => setWriting(true)}>
            <Plus /> Send text
          </button>
        </>
      ) : (
        <section className="panel">
          <ul>
            {staged.map((f, i) => (
              <li key={i}>
                <span className="clip">{f.name}</span>
                <small>{size(f.size)}</small>
                <button
                  className="icon"
                  aria-label={`Leave out ${f.name}`}
                  onClick={() => setStaged(staged.filter((x) => x !== f))}
                >
                  <X />
                </button>
              </li>
            ))}
          </ul>
          <button className="quiet" onClick={() => choose()}>
            <Plus /> Add more
          </button>
          <input
            type="text"
            value={message}
            maxLength={1000}
            placeholder="Message (optional)"
            aria-label="Message (optional)"
            onChange={(e) => setMessage(e.target.value)}
          />
          {devices.length === 1 ? (
            <button className="primary big" onClick={() => send(devices[0])}>
              Send to {devices[0].name}
            </button>
          ) : (
            <p className="hint">Tap a computer below to send.</p>
          )}
        </section>
      )}

      <section aria-label="Computers">
        {staged.length > 0 && devices.length > 1 && <h2>Send to</h2>}
        {devices.map((d) => {
          const state = bloop.state(d.id);
          if (renaming?.id === d.id)
            return (
              <form
                className="device rename"
                key={d.id}
                onSubmit={(e) => {
                  e.preventDefault();
                  bloop.rename(d.id, renaming.value);
                  setRenaming(undefined);
                }}
              >
                <input
                  type="text"
                  className="grow"
                  autoFocus
                  value={renaming.value}
                  maxLength={60}
                  aria-label="Name for this computer"
                  onChange={(e) =>
                    setRenaming({ id: d.id, value: e.target.value })
                  }
                  onKeyDown={(e) => {
                    if (e.key === "Escape") setRenaming(undefined);
                  }}
                />
                <button className="icon" type="submit" aria-label="Save name">
                  <Check />
                </button>
                <button
                  className="icon"
                  type="button"
                  aria-label="Cancel rename"
                  onClick={() => setRenaming(undefined)}
                >
                  <X />
                </button>
              </form>
            );
          if (disconnecting === d.id)
            return (
              <div
                className="device confirm"
                // A different key, so the confirm button is a fresh element
                // and autoFocus moves focus to it, not a reused row button.
                key={`${d.id}:confirm`}
                role="group"
                aria-label={`Disconnect ${d.name}?`}
                onKeyDown={(e) => {
                  if (e.key === "Escape") setDisconnecting(undefined);
                }}
              >
                <p className="grow">
                  Disconnect <strong className="clip">{d.name}</strong>? You can
                  connect it again with a new code.
                  {talk?.may(d.id) &&
                    " Your messages with it go from this phone."}
                </p>
                <button
                  className="primary"
                  autoFocus
                  aria-label={`Confirm disconnect ${d.name}`}
                  onClick={() => {
                    setDisconnecting(undefined);
                    act.disconnect(d.id);
                  }}
                >
                  Disconnect
                </button>
                <button
                  type="button"
                  aria-label={`Keep ${d.name}`}
                  onClick={() => setDisconnecting(undefined)}
                >
                  Keep
                </button>
              </div>
            );
          return (
            <Fragment key={d.id}>
            <div className="device">
              <button
                className="target"
                title={
                  staged.length
                    ? `Send to ${d.name}`
                    : `Choose files for ${d.name}`
                }
                onClick={() => pressed(d)}
              >
                <Laptop aria-hidden />
                <span className="grow">
                  <strong className="clip">{d.name}</strong>
                  <small
                    className={
                      state === "Direct" || state === "Personal relay"
                        ? "ok"
                        : ""
                    }
                  >
                    {!online
                      ? "Offline. Waiting for the network."
                      : {
                          Direct: "Ready",
                          "Personal relay": "Ready · through your personal relay",
                          Relay:
                            "Ready, but slow. Use the same Wi-Fi for full speed.",
                          Looking: "Looking for it…",
                          Away: "Not found. Open Bloop on it.",
                        }[state]}
                  </small>
                  <small className="seen">
                    {lastSeen(d.seen, Date.now())}
                  </small>
                  <small
                    className="trust"
                    data-tier={standing(d.id).tier}
                    title={standing(d.id).detail}
                  >
                    {standing(d.id).label} · Code {standing(d.id).code}
                  </small>
                </span>
                {staged.length > 0 && (
                  <ArrowUpFromLine className="go" aria-hidden />
                )}
              </button>
              {talk?.may(d.id) ? (
                <button
                  className="icon"
                  data-talk={d.id}
                  aria-label={`Messages with ${d.name}${
                    talk.store.unread(d.id)
                      ? `, ${talk.store.unread(d.id)} new`
                      : ""
                  }`}
                  onClick={() => setTalking(d.id)}
                >
                  <MessageSquare />
                  {talk.store.unread(d.id) > 0 && (
                    <span className="badge">{talk.store.unread(d.id)}</span>
                  )}
                </button>
              ) : (
                <button
                  className="icon"
                  aria-label={`Send a note to ${d.name}`}
                  aria-expanded={noting === d.id}
                  onClick={() => setNoting(noting === d.id ? undefined : d.id)}
                >
                  <MessageSquare />
                </button>
              )}
              {bloop.interact && (
                <button
                  className="icon"
                  aria-label={`Call ${d.name}`}
                  onClick={() => setCalling(d.id)}
                >
                  <Phone />
                </button>
              )}
              {bloop.reach && (
                <button
                  className="icon"
                  aria-label={`Reach ${d.name}`}
                  onClick={() => setReaching(d.id)}
                >
                  <Activity />
                </button>
              )}
              <button
                className="icon"
                aria-label={`Rename ${d.name}`}
                onClick={() => setRenaming({ id: d.id, value: d.name })}
              >
                <Pencil />
              </button>
              <button
                className="icon"
                aria-label={`Disconnect ${d.name}`}
                onClick={() => setDisconnecting(d.id)}
              >
                <X />
              </button>
            </div>
            {noting === d.id && (
              <NoteBox
                to={d.name}
                send={(text) => bloop.note(d.id, text)}
                onClose={() => setNoting(undefined)}
              />
            )}
            </Fragment>
          );
        })}
        {devices.length > 0 && !bloop.remembered && (
          <p className="hint" role="status">
            This browser won't save your computers. They will be gone when you
            close Bloop.
          </p>
        )}
        <button className="quiet" onClick={() => setConnecting(true)}>
          <Plus /> Connect another computer
        </button>
      </section>

      {transfers
        .filter((t) => t.state !== "Request")
        .map((t) => {
          // Once the computer has written about this transfer, its words and a
          // Reply field show on the row itself.
          const device = t.sending ? t.again?.to.id : t.from;
          const wrote =
            device &&
            saved.includes(device) &&
            isTransfer(t.transfer) &&
            said(device, t.transfer).some((s) => s.mine === false);
          return row(
            t,
            wrote ? (
              <ReplyBox
                to={nameOf(device)}
                device={device}
                re={t.transfer!}
                send={(text) => bloop.reply(device, t.transfer!, text)}
              />
            ) : undefined,
          );
        })}
      {transfers.some((t) => !over(t) && t.state !== "Request") && (
        <p className="hint" role="status" data-screen={screen}>
          {screen === "on"
            ? "Keep Bloop open until this finishes. Your screen will stay on."
            : "Keep Bloop open and your screen on until this finishes."}
        </p>
      )}

      {
        <section className="recent" aria-label="Recent">
          <div className="line">
            <h2 className="grow">Recent</h2>
            {recent.length > 0 && (
              <button
                className="quiet"
                aria-label="Clear recent transfers"
                onClick={act.clear}
              >
                Clear
              </button>
            )}
          </div>
          {recent.length === 0 && (
            <p className="empty" data-empty="recent">
              Nothing sent or received yet.
            </p>
          )}
          {recent.map((p) => {
            const name = title(p);
            const can = again(p, saved, (id) => held.has(id));
            return (
              <Fragment key={p.id}>
              <div className="line">
                {p.sending ? (
                  <ArrowUpFromLine aria-hidden />
                ) : (
                  <ArrowDownToLine aria-hidden />
                )}
                <span className="grow">
                  <strong className="clip">{name}</strong>
                  <small className="clip">
                    {summary(p, when(p.at, now))}
                  </small>
                  {canReply(p) &&
                    said(p.device, p.re!).some((s) => s.mine === false) && (
                      <small className="clip" data-replied={p.id}>
                        {p.name} replied. Open Details to read it.
                      </small>
                    )}
                </span>
                {(() => {
                  const here = presence(p, saved, (id) => bloop.state(id));
                  return (
                    here && (
                      <small
                        className={here.ok ? "ok" : ""}
                        data-presence={here.label}
                        aria-label={`${p.name} is ${here.label.replace("…", "").toLowerCase()}`}
                      >
                        {here.label}
                      </small>
                    )
                  );
                })()}
                {removed(p, saved) && (
                  <small data-presence="Removed">Computer removed</small>
                )}
                {can !== "none" && (
                  <button
                    aria-label={
                      can === "repeat"
                        ? `Send ${name} again to ${p.name}`
                        : `Choose ${name} again for ${p.name}`
                    }
                    title={
                      can === "repeat"
                        ? undefined
                        : "This phone no longer has these files. Choose them again."
                    }
                    onClick={() => redo(p)}
                  >
                    {can === "repeat" ? "Send again" : "Choose again"}
                  </button>
                )}
              </div>
              {(p.route || p.count > 1 || canReply(p)) && (
                <details className="detail" data-detail={p.id}>
                  <summary>Details</summary>
                  {p.count > 1 && (
                    <ul aria-label={`Files in ${name}`}>
                      {p.names.map((n, i) => (
                        <li key={i}>
                          <span className="clip">{n}</span>
                        </li>
                      ))}
                    </ul>
                  )}
                  {p.count > p.names.length && (
                    <small>and {p.count - p.names.length} more</small>
                  )}
                  <small data-route={p.route}>
                    {p.count === 1 ? "1 file" : `${p.count} files`} ·{" "}
                    {size(p.total)}
                    {p.route ? ` · ${routeWords(p.route)}` : ""}
                  </small>
                  {canReply(p) && (
                    <ReplyBox
                      to={p.name}
                      device={p.device}
                      re={p.re!}
                      send={(text) => bloop.reply(p.device, p.re!, text)}
                    />
                  )}
                </details>
              )}
              </Fragment>
            );
          })}
        </section>
      }
      <MessageSettings bloop={bloop} />
      <InteractSettings bloop={bloop} />
      <ReachSettings bloop={bloop} />
      <RelaySettings bloop={bloop} />
    </main>
  );
}

function Row({
  t,
  bloop,
  remove,
  retry,
  reply,
}: {
  t: Transfer;
  bloop: Bloop;
  remove(): void;
  retry?: () => void;
  /** The thread with the computer, once it has written about this transfer. */
  reply?: ReactNode;
}) {
  const [saved, setSaved] = useState(false);
  const [problem, setProblem] = useState("");
  const [asking, setAsking] = useState(false);
  const moving = ["Preparing", "Sending", "Receiving"].includes(t.state);
  const part = t.total ? Math.min(1, (t.done ?? 0) / t.total) : 0;
  const text = status(t);
  async function save() {
    const list = files(t.id);
    setProblem("");
    try {
      const how = await deliver(
        list,
        navigator.canShare?.({ files: list })
          ? (f) => navigator.share({ files: f })
          : undefined,
        (file) => {
          const a = document.createElement("a");
          a.href = URL.createObjectURL(file);
          a.download = file.name;
          a.click();
          setTimeout(() => URL.revokeObjectURL(a.href), 60000);
        },
      );
      if (how === "gone")
        setProblem("These files are no longer on this phone.");
      else if (how !== "closed") setSaved(true);
    } catch {
      setProblem("Your phone could not save these. Try again.");
    }
  }
  const waiting = unsaved(t);
  if (asking && over(t))
    return (
      <section
        className="transfer"
        role="group"
        aria-label={`Remove ${t.title}?`}
        onKeyDown={(e) => {
          if (e.key === "Escape") setAsking(false);
        }}
      >
        <div className="line confirm">
          <p className="grow">
            Remove <strong className="clip">{t.title}</strong> without saving?
            The files will be gone from this phone.
          </p>
          <button
            className="primary"
            autoFocus
            aria-label={`Confirm remove ${t.title}`}
            onClick={() => {
              setAsking(false);
              remove();
            }}
          >
            Remove
          </button>
          <button onClick={() => setAsking(false)}>Keep</button>
        </div>
      </section>
    );
  return (
    <section className="transfer">
      <div className="line">
        {t.state === "Complete" && t.sending ? (
          <Check className="ok" aria-hidden />
        ) : t.sending ? (
          <ArrowUpFromLine aria-hidden />
        ) : (
          <ArrowDownToLine aria-hidden />
        )}
        <span className="grow">
          <strong className="clip">{t.title}</strong>
          <small className={t.state === "Failed" ? "bad" : ""} role="status">
            {problem || text}
          </small>
        </span>
        {retry && (
          <button className="primary" onClick={retry}>
            Retry
          </button>
        )}
        {waiting && (
          <button className={saved ? "" : "primary"} onClick={save}>
            {saved ? "Save again" : "Save"}
          </button>
        )}
        <button
          className="icon"
          aria-label={
            over(t) ? `Remove ${t.title} from the list` : `Cancel ${t.title}`
          }
          onClick={() => {
            if (!over(t)) bloop.cancel(t.id);
            else if (confirmRemove(t, saved)) setAsking(true);
            else remove();
          }}
        >
          <X />
        </button>
      </div>
      {moving && (
        <progress value={part} max={1} aria-label={`${t.title} progress`} />
      )}
      {slowPhoneHint(t) && <p className="hint">{slowPhoneHint(t)}</p>}
      {reply}
    </section>
  );
}

function Connect({
  bloop,
  done,
  cancel,
}: {
  bloop: Bloop;
  done(d: Device): void;
  cancel?: () => void;
}) {
  // The code is only ever typed. It is never read from, or put in, a web address.
  const [code, setCode] = useState("");
  const [name, setName] = useState(phoneName);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  /** A computer that accepted the code, not saved until its ID is confirmed. */
  const [found, setFound] = useState<Device>();
  /** Which Connect press is current; a stopped or replaced one is ignored. */
  const attempt = useRef(0);
  if (found)
    return (
      <main>
        <h1>Check this is your computer</h1>
        <p>
          Look at <b>{found.name}</b>. Its Connect a phone window should show
          these same four groups.
        </p>
        <p className="code" aria-label="Safety ID">
          <code>{safety(found.id)}</code>
        </p>
        <div className="pair">
          <button
            onClick={() => {
              setFound(undefined);
              setCode("");
              setBusy(false);
            }}
          >
            They differ
          </button>
          <button
            className="primary"
            onClick={() => {
              bloop.add(found);
              done(found);
            }}
          >
            They match
          </button>
        </div>
      </main>
    );
  return (
    <main>
      <h1>Connect your computer</h1>
      <Offline />
      <p data-steps>
        On your computer, open Bloop and choose <b>Connect a phone</b>. Type
        the code it shows.
      </p>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const turn = ++attempt.current;
          setBusy(true);
          setError("");
          try {
            const device = await bloop.pair(code, name.trim() || phoneName);
            // The person gave up while waiting: a late answer is dropped.
            if (turn === attempt.current) setFound(device);
          } catch (e) {
            if (turn !== attempt.current) return;
            setError(
              (e as Error)?.message ||
                "Could not connect. Check the code and try again.",
            );
            setBusy(false);
          }
        }}
      >
        <label className="field">
          Code
          <input
            type="text"
            className="code"
            value={code}
            onChange={(e) => setCode(e.target.value)}
            onPaste={(e) => {
              // Browsers differ on pasted line breaks (some join the words),
              // so a multi-line or padded paste is put in as one clean line.
              const raw = e.clipboardData.getData("text");
              const clean = tidy(raw);
              if (clean === raw) return;
              e.preventDefault();
              const { selectionStart: from, selectionEnd: to } = e.currentTarget;
              const at = from ?? code.length;
              setCode(code.slice(0, at) + clean + code.slice(to ?? at));
            }}
            placeholder="4821 violet lantern moss"
            autoCapitalize="none"
            autoCorrect="off"
            autoComplete="off"
            spellCheck={false}
            enterKeyHint="go"
          />
        </label>
        <label className="field">
          This phone's name
          <input
            type="text"
            value={name}
            maxLength={50}
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <p className="bad" role="alert">
          {error}
        </p>
        <button className="primary big" disabled={busy || !code.trim()}>
          {busy ? "Connecting…" : "Connect"}
        </button>
        {busy && (
          <button
            type="button"
            className="quiet"
            onClick={() => {
              attempt.current++;
              setBusy(false);
            }}
          >
            Stop connecting
          </button>
        )}
        {cancel && (
          <button type="button" className="quiet" onClick={cancel}>
            Back
          </button>
        )}
      </form>
    </main>
  );
}

/** iPhone apps on the Home Screen do not share anything with Safari, so
    connecting first would have to be done twice. */
function Install({ skip }: { skip(): void }) {
  return (
    <main>
      <h1>Add Bloop to your Home Screen</h1>
      <ol>
        <li>
          Tap <b>Share</b> in Safari's toolbar.
        </li>
        <li>
          Choose <b>Add to Home Screen</b>, then <b>Add</b>.
        </li>
        <li>
          Open <b>Bloop</b> from your Home Screen and connect your computer
          there.
        </li>
      </ol>
      <p>
        No App Store needed. Files are encrypted between your phone and your
        computer.
      </p>
      <button className="quiet" onClick={skip}>
        Use it in Safari this time
      </button>
    </main>
  );
}

/** The whole phone app. `open` starts the engine; only the offline browser
    checks (mock-app.html) pass anything but the real one. */
export function Shell({ open }: { open?: Opener }) {
  const [bloop, setBloop] = useState<Bloop>();
  const [transfers, setTransfers] = useState<Transfer[]>([]);
  const [, redraw] = useState(0);
  const [skipped, setSkipped] = useState(false);
  const [problem, setProblem] = useState("");
  const known = useRef<Bloop>(undefined);
  const install = apple && !installed && !skipped;
  const [past, setPast] = useState<Past[]>(readHistory);
  const recorded = useRef(new Set<string>());
  // The engine asks about a computer's reply at once, outside any render, so
  // it reads the latest lists from here.
  const lists = useRef({ past, transfers });
  lists.current = { past, transfers };
  /** Whether this phone had the transfer `re` with the computer `device`:
      in the live list or in Recent. A reply about anything else is refused. */
  const knows = (device: string, re: string) =>
    lists.current.past.some((p) => p.device === device && p.re === re) ||
    lists.current.transfers.some(
      (t) =>
        t.transfer === re &&
        (t.sending ? t.again?.to.id === device : t.from === device),
    );
  const heard = (n: Heard) =>
    hear(n, known.current?.devices.map((d) => d.id) ?? [], knows);

  // A transfer that ends joins the recent list once.
  useEffect(() => {
    const ended: Past[] = [];
    for (const t of transfers) {
      if (!over(t) || recorded.current.has(t.id)) continue;
      recorded.current.add(t.id);
      const device = t.sending
        ? t.again && { id: t.again.to.id, name: t.again.to.name }
        : t.from && { id: t.from, name: t.device };
      if (!device) continue;
      const names = t.sending
        ? (t.again?.files.map((f) => f.name) ?? [])
        : (t.files?.map((f) => f.name) ?? []);
      if (!names.length) continue;
      const entry = describe(t, device, names, Date.now(), {
        route: routeOf(t.direct, t.personal),
        re: t.transfer,
      });
      if (!entry) continue;
      if (t.state === "Complete") known.current?.seen(device.id);
      ended.push(entry);
      if (t.sending && t.again) held.set(t.id, t.again.files);
    }
    // The live list is newest first; add the oldest first so order matches.
    ended.reverse();
    if (ended.length)
      setPast((all) => ended.reduce((l, p) => record(l, p), all));
  }, [transfers]);

  // Store the description only, and let go of files no longer listed.
  useEffect(() => {
    for (const id of held.keys())
      if (!past.some((p) => p.id === id) && !transfers.some((t) => t.id === id))
        held.delete(id);
    try {
      localStorage.setItem(HISTORY_KEY, JSON.stringify(past));
    } catch {
      // Storage full or refused: the list still works for this visit.
    }
  }, [past]);

  // An entry for a computer removed elsewhere stays readable: the list marks
  // it "Computer removed" and offers no send again. Disconnecting here drops
  // that computer's entries (see `disconnect` below).

  useEffect(() => {
    if (install) return;
    const change = (c: Change) => {
      if (discarded(c)) forget(c.id);
      setTransfers((all) =>
        merge(all, c, performance.now(), {
          title: label(c.files?.map((f) => f.name) ?? ["Files"]),
          sending: false,
          device:
            known.current?.devices.find((d) => d.id === c.from)?.name ??
            "your computer",
        }),
      );
    };
    Bloop.start(change, () => redraw((n) => n + 1), open, heard).then(
      (b) => {
        known.current = b;
        setBloop(b);
      },
      () =>
        setProblem("This browser cannot run Bloop. Update it and try again."),
    );
  }, [install]);

  // A request nobody has answered yet moves nothing, so it needs no wake lock.
  const busy = transfers.some((t) => !over(t) && t.state !== "Request");
  const [screen, setScreen] = useState<Screen>("off");
  useEffect(() => {
    if (!busy) {
      setScreen("off");
      return;
    }
    // A locked phone stops web apps, so keep the screen on during a transfer.
    if (!navigator.wakeLock) {
      setScreen("manual");
      return;
    }
    let lock: WakeLockSentinel | undefined;
    let asking = false;
    let ended = false;
    setScreen("manual");
    const hold = async () => {
      // The browser lets go of the lock when the page is hidden.
      if (document.hidden || lock || asking || ended) return;
      asking = true;
      try {
        const got = await navigator.wakeLock.request("screen");
        if (ended) return void got.release();
        lock = got;
        got.addEventListener("release", () => {
          if (lock === got) lock = undefined;
          if (!ended) setScreen("manual");
        });
        setScreen("on");
      } catch {
        // Low battery or a policy: the cue asks the person instead.
        if (!ended) setScreen("manual");
      } finally {
        asking = false;
      }
    };
    void hold();
    document.addEventListener("visibilitychange", hold);
    return () => {
      ended = true;
      document.removeEventListener("visibilitychange", hold);
      void lock?.release();
    };
  }, [busy]);

  if (install) return <Install skip={() => setSkipped(true)} />;
  if (problem)
    return (
      <main>
        <h1>Bloop</h1>
        <p>{problem}</p>
      </main>
    );
  if (!bloop)
    return (
      <main>
        <h1>Bloop</h1>
        <p>Starting…</p>
      </main>
    );
  return (
    <App
      bloop={bloop}
      transfers={transfers}
      screen={screen}
      past={past}
      act={{
        add: (t) => setTransfers((all) => [t, ...all]),
        remove: (id) => {
          forget(id);
          setTransfers((all) => all.filter((t) => t.id !== id));
        },
        disconnect: (id) => {
          // Nothing of a disconnected computer stays live: its unanswered
          // requests are declined and its moving transfers canceled.
          const gone = new Set<string>();
          for (const e of ending(transfers, id)) {
            if (e.do === "decline") {
              bloop.decline(e.id);
              forget(e.id);
              gone.add(e.id);
            } else bloop.cancel(e.id);
          }
          if (gone.size)
            setTransfers((all) => all.filter((t) => !gone.has(t.id)));
          bloop.remove(id);
          forgetReplies(id);
          setPast((all) => without(all, id));
        },
        clear: () => setPast([]),
      }}
    />
  );
}

