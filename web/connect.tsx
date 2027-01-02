// Connecting another device: this phone types the code a device shows, or
// shows one itself. Nothing is saved before the person compared the safety ID.
import { useEffect, useRef, useState } from "react";
import { ChevronLeft } from "lucide-react";
import { useAwake } from "./awake";
import type { Bloop, Device } from "./bloop";
import { safety, tidy } from "./flow";
import { Offline } from "./network";

export const apple =
  /iPhone|iPad|iPod/.test(navigator.userAgent) ||
  (/Mac/.test(navigator.userAgent) && navigator.maxTouchPoints > 1);
const phoneName = /iPad/.test(navigator.userAgent)
  ? "iPad"
  : apple
    ? "iPhone"
    : /Android/.test(navigator.userAgent)
      ? "Android phone"
      : "Browser";

export function Connect({
  bloop,
  done,
  cancel,
}: {
  bloop: Bloop;
  done(d: Device): void;
  cancel?: () => void;
}) {
  const [showing, setShowing] = useState(false);
  const [name, setName] = useState(phoneName);
  /** A device that joined, not saved until its ID is confirmed, and whether it
      typed this phone's code or this phone typed its. */
  const [found, setFound] = useState<{ d: Device; typed: boolean }>();
  const top = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (cancel || found) top.current?.focus();
  }, [!found]);
  if (found) {
    const { d, typed } = found;
    // Both screens show the same four groups: those of the one with the code.
    const id = typed ? d.id : bloop.id;
    return (
      <main>
        <h1 ref={top} tabIndex={-1}>
          Check this is your {d.phone ? "phone" : "computer"}
        </h1>
        <p>
          Look at <b>{d.name}</b>.{" "}
          {!typed
            ? "It should show these same four groups."
            : d.phone
              ? "Under its code it should show these same four groups."
              : "Its Connect a phone window should show these same four groups."}
        </p>
        <p className="code" aria-label="Safety ID">
          <code>{safety(id)}</code>
        </p>
        <div className="pair">
          <button onClick={() => setFound(undefined)}>They differ</button>
          <button
            className="primary"
            onClick={() => {
              bloop.add(d);
              done(d);
            }}
          >
            They match
          </button>
        </div>
      </main>
    );
  }
  return (
    <main>
      <div className="line">
        {cancel && (
          <button className="icon back" aria-label="Back" onClick={cancel}>
            <ChevronLeft />
          </button>
        )}
        <h1 className="grow" ref={top} tabIndex={-1}>
          Connect a device
        </h1>
      </div>
      <Offline />
      <div className="choice" role="group" aria-label="How to connect">
        <button aria-pressed={!showing} onClick={() => setShowing(false)}>
          Type a code
        </button>
        <button aria-pressed={showing} onClick={() => setShowing(true)}>
          Show a code
        </button>
      </div>
      {showing ? (
        <ShowCode
          bloop={bloop}
          name={name.trim() || phoneName}
          joined={(d) => setFound({ d, typed: false })}
        />
      ) : (
        <TypeCode
          bloop={bloop}
          name={name.trim() || phoneName}
          joined={(d) => setFound({ d, typed: true })}
        >
          <label className="field">
            This phone's name
            <input
              type="text"
              value={name}
              maxLength={50}
              onChange={(e) => setName(e.target.value)}
            />
          </label>
        </TypeCode>
      )}
    </main>
  );
}

function TypeCode({
  bloop,
  name,
  joined,
  children,
}: {
  bloop: Bloop;
  name: string;
  joined(d: Device): void;
  children: React.ReactNode;
}) {
  // The code is only ever typed. It is never read from, or put in, a web address.
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  /** Which Connect press is current; a stopped or replaced one is ignored. */
  const attempt = useRef(0);
  useEffect(() => () => void attempt.current++, []);
  return (
    <>
      <ul className="ways" data-steps>
        <li>
          <span>
            <b>A computer:</b> open Bloop on it and choose{" "}
            <b>Connect a phone</b>.
          </span>
        </li>
        <li>
          <span>
            <b>Another phone:</b> open Bloop on it, choose{" "}
            <b>Connect a device</b>, then <b>Show a code</b>.
          </span>
        </li>
      </ul>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const turn = ++attempt.current;
          setBusy(true);
          setError("");
          try {
            const device = await bloop.pair(code, name);
            // The person gave up while waiting: a late answer is dropped.
            if (turn === attempt.current) joined(device);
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
              const { selectionStart: from, selectionEnd: to } =
                e.currentTarget;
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
        {children}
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
      </form>
    </>
  );
}

function ShowCode({
  bloop,
  name,
  joined,
}: {
  bloop: Bloop;
  name: string;
  joined(d: Device): void;
}) {
  const [code, setCode] = useState("");
  const [problem, setProblem] = useState("");
  const [turn, setTurn] = useState(0);
  useAwake(!!code);
  useEffect(() => {
    let live = true;
    let stop = () => {};
    setCode("");
    setProblem("");
    bloop
      .show(name)
      .then(async (s) => {
        // Once it ended there is nothing left to stop.
        stop = s.stop;
        if (!live) return s.stop();
        setCode(s.code);
        const device = await s.ended;
        if (live) joined(device);
      })
      .catch((e) => {
        if (!live) return;
        setCode("");
        setProblem(
          (e as Error)?.message || "Could not make a code. Try again.",
        );
      });
    return () => {
      live = false;
      stop();
    };
  }, [bloop, turn]);
  return (
    <>
      <p>
        On the other phone, open Bloop, choose <b>Connect a device</b> and type
        this code.
      </p>
      <section className="panel shown" aria-live="polite">
        {problem ? (
          <>
            <p className="bad" role="alert">
              {problem}
            </p>
            <button
              className="primary big"
              onClick={() => setTurn((n) => n + 1)}
            >
              Make a new code
            </button>
          </>
        ) : code ? (
          <>
            <p className="code words" aria-label="Your code">
              <code>{code}</code>
            </p>
            <small>
              This phone’s safety ID, to compare after:{" "}
              <code data-own>{safety(bloop.id)}</code>
            </small>
          </>
        ) : (
          <p role="status">Making a code…</p>
        )}
      </section>
      {code && (
        <small role="status">
          Waiting for the other phone. Keep Bloop open on both.
        </small>
      )}
    </>
  );
}
