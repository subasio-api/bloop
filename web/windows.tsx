// A window of a computer on the phone, with the agent that may work in it.
import { useState } from "react";
import { MousePointer2 } from "lucide-react";
import type { Window } from "../ui/far";
import { WindowPage } from "../ui/window-page";
import { AgentCard, AgentState, useAct } from "./agent";
import { useAwake } from "./awake";
import type { Pulse } from "./pulse";

export function WindowPlace({
  pulse,
  window: shown,
  back,
}: {
  pulse: Pulse;
  window: Window;
  back(): void;
}) {
  useAwake(true);
  const agent = pulse.allowed?.agent;
  const helps = agent && agent.state !== "away" ? agent : undefined;
  const { asked } = pulse;
  const wants =
    asked?.kind === "touch" && asked.card.touch.window === shown.id
      ? asked.card.touch
      : undefined;
  const [question, setQuestion] = useState("");
  const [sent, setSent] = useState(false);
  const { busy, act, trouble } = useAct();
  return (
    <main className="pulse">
      <WindowPage
        name={pulse.device.name}
        see={pulse.see}
        window={shown}
        back={back}
        note={
          helps && "Using it yourself stops the agent until you let it go on."
        }
        over={
          helps &&
          wants && (
            <div className="ghost-place" aria-hidden="true">
              <span
                className="ghost"
                data-at={wants.at.join()}
                style={{
                  left: `${(wants.at[0] / 65535) * 100}%`,
                  top: `${(wants.at[1] / 65535) * 100}%`,
                }}
              >
                <MousePointer2 />
              </span>
            </div>
          )
        }
        beside={
          helps && (
            <section className="panel" aria-label="The agent">
              <AgentState agent={helps} pulse={pulse} busy={busy} act={act} />
              <AgentCard pulse={pulse} busy={busy} act={act} />
              <form
                className="typed"
                onSubmit={(e) => {
                  e.preventDefault();
                  setSent(false);
                  void act("show", () =>
                    pulse.showAgent(shown.id, question.trim()),
                  ).then((ok) => {
                    if (!ok) return;
                    setQuestion("");
                    setSent(true);
                  });
                }}
              >
                <input
                  type="text"
                  aria-label="Question for the agent"
                  placeholder="A question, if you like"
                  maxLength={500}
                  value={question}
                  onChange={(e) => {
                    setQuestion(e.target.value);
                    setSent(false);
                  }}
                />
                <button disabled={!!busy}>
                  {busy === "show" ? "Sending…" : "Ask about this"}
                </button>
              </form>
              <small role="status">
                {sent
                  ? "A picture of this window waits for the agent."
                  : "The agent gets one picture of this window."}
              </small>
              {trouble}
            </section>
          )
        }
      />
    </main>
  );
}
