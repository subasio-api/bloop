import { ArrowRightLeft, ArrowUpFromLine, Check, Copy } from "lucide-react";
import { cmd } from "./api";
import type { Model } from "./model";

export function ShareDialogs({ app }: { app: Model }) {
  const {
    modal,
    busy,
    qr,
    ticket,
    edit,
    copied,
    copy,
    textDraft,
    setTextDraft,
    phone,
    phoneInterface,
    setPhoneInterface,
    phoneInterfaces,
    receive,
    stageText,
    act,
    report,
  } = app;
  return (
    <>
      {modal === "Phone without internet" && (
        <>
          <p>
            This connection uses unencrypted HTTP. Anyone with the link can
            upload files and download your staged files. Only start on trusted
            private Wi-Fi. Sharing stays on in the tray until you stop it, quit
            Bloop or reach 12 hours.
          </p>
          {phoneInterfaces.length > 0 && (
            <label className="phone-interface">
              Network interface
              <select
                aria-label="Phone network interface"
                value={phoneInterface}
                onChange={(e) => setPhoneInterface(e.target.value)}
              >
                <option value="">Automatic · {phoneInterfaces[0][1]}</option>
                {phoneInterfaces.map(([label, ip]) => (
                  <option key={ip} value={ip}>
                    {label} · {ip}
                  </option>
                ))}
              </select>
            </label>
          )}
          <small>
            Phone and computer must be on the same reachable private network. If
            the QR code cannot open, stop sharing and choose the hotspot or
            Wi-Fi interface.
          </small>
          <button className="wide" disabled={!!busy} onClick={phone}>
            {busy || "Start local session"}
          </button>
        </>
      )}
      {modal === "Receive ticket" && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void receive();
          }}
        >
          <p>Paste a ticket to review the files before accepting.</p>
          <textarea
            autoFocus
            aria-label="Transfer ticket"
            placeholder="bloop1-…"
            value={ticket}
            onChange={(e) => edit(e.target.value)}
          />
          <button className="primary wide" disabled={!ticket.trim()}>
            <ArrowRightLeft />
            Connect
          </button>
        </form>
      )}
      {modal === "Send text" && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void stageText();
          }}
        >
          <p>
            Write a note. It will be sent as a plain text file the recipient can
            open or copy from.
          </p>
          <textarea
            autoFocus
            aria-label="Text to send"
            placeholder="Type or paste your text…"
            value={textDraft}
            onChange={(e) => setTextDraft(e.target.value)}
          />
          <button className="primary wide" disabled={!textDraft.trim()}>
            <ArrowUpFromLine /> Add text to send
          </button>
        </form>
      )}
      {qr && (
        <>
          <p>
            {modal === "Phone & browser"
              ? "Scan on the same Wi-Fi. This unencrypted session shares the original selection, even with this window closed. Keep the computer awake. Stop sharing to change files."
              : "Paste this private ticket into Receive ticket in Bloop on a computer. Never search it. For a phone, use Connect a phone instead."}
          </p>
          {modal === "Phone & browser" && (
            <button className="wide" onClick={() => act("stop")}>
              Stop sharing
            </button>
          )}
          {modal === "Phone & browser" && (
            <div className="qr" dangerouslySetInnerHTML={{ __html: qr.svg }} />
          )}
          <input
            aria-label="Share address"
            readOnly
            value={qr.text}
            onFocus={(e) => e.target.select()}
          />
          <button
            className="wide primary"
            onClick={() =>
              cmd("copy", qr.text)
                .then(() => copy(true))
                .catch((e) => report(e))
            }
          >
            {copied ? <Check /> : <Copy />}
            {copied
              ? "Copied"
              : "Copy " + (modal === "Share ticket" ? "ticket" : "link")}
          </button>
        </>
      )}
    </>
  );
}
