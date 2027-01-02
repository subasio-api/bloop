// Bloop Reach on the desktop: the conversation with this computer, or with another
// one of the person's. The phone shows the same (web/pulse-view.tsx).
import { useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { ChevronLeft } from "lucide-react";
import { AWAY, Far, OFF, sentence, type Line, type Window } from "./far";
import { FarView } from "./far-view";
import { GlassConnect, type Whole } from "./glass-connect";
import { Room, type Way } from "./room";
import { RoomView } from "./room-view";
import { WindowPage } from "./window-page";

let streams = 0;
let fresh = true;
/** Ask this computer, or another one by its id. */
async function ask(
  id: string,
  ask: object,
  on: (answer: any) => boolean,
): Promise<string> {
  // Whatever this page listened to before it was loaded again.
  if (fresh) await invoke("reach_leave", {});
  fresh = false;
  const stream = ++streams;
  let last: Promise<unknown> = Promise.resolve();
  const channel = new Channel<unknown>();
  // The last answer can come after the call has returned.
  let came = () => {};
  const answered = new Promise<void>((ok) => (came = ok));
  let wants = true;
  channel.onmessage = (a) => {
    if (wants && !on(a)) {
      wants = false;
      last = invoke("reach_leave", { stream });
    }
    came();
  };
  const how = await invoke<string>("reach_ask", {
    id,
    ask,
    stream,
    on: channel,
  });
  if (how === "done") await answered;
  await last;
  return how;
}
const fail = (e: unknown): never => {
  throw new Error(typeof e === "string" ? e : AWAY);
};
/** All of another computer, in a window of its own. */
const wholeOf = (id: string): Whole => ({
  connect(mode, beside, heard) {
    const on = new Channel<Parameters<typeof heard>[0]>();
    on.onmessage = heard;
    return invoke<string>("reach_screen", { id, mode, ...beside, on });
  },
  end: () => void invoke("reach_screen_end", { id }),
});
export const lineTo = (id: string): Line => ({
  ask: (a, on) => ask(id, a, on),
  end: () => void invoke("reach_end", { id }),
  async see(lease, window, page) {
    const stream = ++streams;
    const on = new Channel<ArrayBuffer>();
    on.onmessage = (m) => page(new Uint8Array(m));
    const args = { id, lease, window, stream, on };
    await invoke("reach_glass", args).catch(fail);
    return {
      say: (text) =>
        void invoke("reach_touch", { stream, up: JSON.parse(text) }),
      free: () => void invoke("reach_leave", { stream }),
    };
  },
  key: () => invoke<object>("reach_key").catch(fail),
  sign: (card) => invoke<object>("reach_sign", { id, card }).catch(fail),
});
/** This computer needs no lock: whoever is at it is the person. */
const here: Way = {
  lease: "",
  sentence,
  async ask(a) {
    let answer: any;
    const how = await ask("", a, (x) => {
      answer = x;
      return false;
    });
    if (!answer) throw new Error(how === "off" ? OFF : AWAY);
    return answer;
  },
  stream: (a, on) => ask("", a, on),
};

function Here() {
  const [, redraw] = useState(0);
  const [room, setRoom] = useState<Room>();
  const draft = useRef({ line: "" });
  useEffect(() => {
    const r = new Room(here, () => redraw((n) => n + 1));
    setRoom(r);
    return () => r.end();
  }, []);
  if (!room) return null;
  if (room.state === "shut")
    return (
      <div className="empty">
        <div className="grow" role="status">
          {sentence(room.why)}
        </div>
        <button onClick={() => void room.hear()}>Go on</button>
      </div>
    );
  return <RoomView room={room} name="this computer" draft={draft} />;
}
function There({
  id,
  name,
  sees,
}: {
  id: string;
  name: string;
  sees: boolean;
}) {
  const [, redraw] = useState(0);
  const [far, setFar] = useState<Far>();
  const [seen, setSeen] = useState<Window>();
  useEffect(() => {
    const f = new Far(lineTo(id), { id, name }, () => redraw((n) => n + 1));
    setFar(f);
    return () => f.end();
  }, [id]);
  if (!far) return null;
  if (seen)
    return (
      <WindowPage
        name={name}
        see={far.see}
        window={seen}
        back={() => setSeen(undefined)}
      />
    );
  return (
    <FarView
      far={far}
      here="computer"
      proof={
        navigator.userAgent.includes("Mac")
          ? "Touch ID or your Mac password"
          : "Windows Hello"
      }
      see={setSeen}
      whole={
        sees
          ? (allowed) => (
              <GlassConnect
                id={id}
                name={name}
                whole={wholeOf(id)}
                allowed={allowed}
              />
            )
          : undefined
      }
    />
  );
}
/** `id` is empty for this computer. */
export function ReachRoom({
  id,
  name,
  sees = false,
  back,
}: {
  id: string;
  name: string;
  /** Whether this computer can show another one's screen. */
  sees?: boolean;
  back: () => void;
}) {
  return (
    <section className="feature reach-room" aria-label={`Reach ${name}`}>
      <div className="line heading">
        <button className="plain" aria-label="Back" onClick={back}>
          <ChevronLeft />
        </button>
        <h2 className="grow clip">{name}</h2>
      </div>
      {id ? <There id={id} name={name} sees={sees} /> : <Here />}
    </section>
  );
}
