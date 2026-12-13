import { useEffect, useRef, useState } from 'react';
import { motion } from 'motion/react';
import { MessageCircle, Send } from 'lucide-react';
import { useSlice } from './useSlice.ts';
import { current, usePersonOf } from './hooks.ts';
import { useNow } from './bits.tsx';
import { tint } from '../lib/people.ts';
import { FoldedText } from './ShowMore.tsx';

/** Three bouncing dots for "typing…". */
function TypingDots() {
  return (
    <span className="inline-flex items-end gap-0.5" aria-hidden>
      {[0, 1, 2].map((i) => (
        <motion.span
          key={i}
          className="size-1.5 rounded-full bg-violet"
          animate={{ y: [0, -4, 0] }}
          transition={{ duration: 0.6, repeat: Infinity, delay: i * 0.12 }}
        />
      ))}
    </span>
  );
}

/** Side panel on desktop, its own tab on phones. Messages go peer to peer and vanish with the room. */
export function Chat({ active }: { active: boolean }) {
  const { chat, typing, me } = useSlice('chat', 'typing', 'me');
  const personOf = usePersonOf();
  const now = useNow(1000);
  const [text, setText] = useState('');
  const list = useRef<HTMLDivElement>(null);
  const typers = Object.entries(typing)
    .filter(([, t]) => now - t < 3500)
    .map(([k]) => personOf(k).name);

  useEffect(() => {
    list.current?.scrollTo({ top: list.current.scrollHeight, behavior: 'smooth' });
  }, [chat, active]);

  const send = () => {
    if (!text.trim()) return;
    current.mesh?.messages.chat(text.trim());
    setText('');
  };

  return (
    <aside
      aria-label="Room chat"
      className={`flex min-h-0 flex-col bg-card text-text lg:w-96 lg:border-l lg:border-edge xl:max-2xl:w-80 ${active ? 'max-lg:flex-1' : 'max-lg:hidden'}`}
    >
      <h2 className="flex h-[3.75rem] shrink-0 items-center gap-2 px-5 font-display text-lg font-bold">
        <MessageCircle size={22} aria-hidden /> Chat
        <span className="ml-1 text-sm font-normal text-muted">Talk with everyone here</span>
      </h2>
      <div
        ref={list}
        data-testid="chat-list"
        className="flex flex-1 flex-col gap-3 overflow-y-auto px-5 pb-3"
      >
        {chat.length === 0 && (
          <p className="text-sm text-muted">
            Messages go straight to everyone in the room and disappear when it closes.
          </p>
        )}
        {chat.map((m) => {
          const p = personOf(m.from);
          const mine = m.from === me?.key;
          return (
            <div
              key={m.id}
              className={`max-w-[85%] rounded-xl border-2 px-4 py-2 ${mine ? 'self-end rounded-br-md' : 'self-start rounded-bl-md'}`}
              style={{ background: tint(p.color, mine ? 45 : 28), borderColor: p.color }}
            >
              <div className="text-xs font-extrabold text-text">
                {p.name} ·{' '}
                {new Date(m.at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}
              </div>
              <FoldedText text={m.body} />
            </div>
          );
        })}
      </div>
      <p
        className="flex h-6 items-center gap-2 px-5 text-xs font-bold text-muted"
        aria-live="polite"
      >
        {typers.length > 0 && <TypingDots />}
        {typers.length ? `${typers.join(', ')} ${typers.length > 1 ? 'are' : 'is'} typing…` : ''}
      </p>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          send();
        }}
        className="flex gap-2 p-4 pt-1"
      >
        <input
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            current.mesh?.messages.typing();
          }}
          aria-label="Chat message"
          placeholder="Write a message"
          className="min-w-0 flex-1 rounded-xl border-2 border-line bg-bg px-4 py-3 text-text outline-none placeholder:text-muted focus:border-violet"
        />
        <button aria-label="Send chat message" className="btn tone-violet !px-4">
          <Send size={20} />
        </button>
      </form>
    </aside>
  );
}
