import { useEffect, useRef, useState } from 'react';
import { MessageCircle, Send } from 'lucide-react';
import { useBloop } from '../store.ts';
import { current, usePersonOf } from './hooks.ts';
import { TypingDots, useNow } from './bits.tsx';
import { tint } from '../lib/people.ts';
import { FoldedText } from './ShowMore.tsx';

/** Side panel on desktop, swipe-up drawer on phones. Messages go peer to peer and vanish with the room. */
export function Chat() {
  const { chat, typing, me } = useBloop();
  const personOf = usePersonOf();
  const now = useNow(1000);
  const [open, setOpen] = useState(false);
  const [text, setText] = useState('');
  const [seen, setSeen] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const startY = useRef<number | null>(null);
  const typers = Object.entries(typing)
    .filter(([, t]) => now - t < 3500)
    .map(([k]) => personOf(k).name);
  const unread = open ? 0 : chat.filter((m) => m.from !== me?.key).length - seen;

  useEffect(() => {
    list.current?.scrollTo({ top: list.current.scrollHeight, behavior: 'smooth' });
    // Syncs the unread counter with the visible list while the drawer is open.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    if (open) setSeen(chat.filter((m) => m.from !== me?.key).length);
  }, [chat, open, me]);

  const send = () => {
    if (!text.trim()) return;
    current.mesh?.chat(text.trim());
    setText('');
  };

  return (
    <aside
      aria-label="Room chat"
      className={`fixed inset-x-0 bottom-0 z-30 flex h-[75vh] flex-col rounded-t-[2rem] border border-b-0 border-edge bg-card text-text shadow-[var(--elev-lg)] transition-transform duration-300 lg:static lg:z-auto lg:h-auto lg:w-96 lg:translate-y-0 lg:rounded-none lg:border-y-0 lg:border-r-0 lg:shadow-none ${open ? 'translate-y-0' : 'translate-y-[calc(100%-3.75rem)]'}`}
    >
      <button
        onClick={() => setOpen((o) => !o)}
        onPointerDown={(e) => (startY.current = e.clientY)}
        onPointerUp={(e) => {
          const dy = startY.current === null ? 0 : e.clientY - startY.current;
          if (dy < -30) setOpen(true);
          if (dy > 30) setOpen(false);
          startY.current = null;
        }}
        aria-expanded={open}
        className="flex h-[3.75rem] shrink-0 items-center gap-2 px-5 font-display text-lg font-bold lg:pointer-events-none"
      >
        <span className="absolute left-1/2 top-2 h-1.5 w-12 -translate-x-1/2 rounded-full bg-line lg:hidden" />
        <MessageCircle size={22} /> Chat
        <span className="ml-1 hidden text-sm font-normal text-muted sm:inline">
          Talk with everyone here
        </span>
        {unread > 0 && (
          <span className="rounded-full border-2 border-edge bg-coral px-2 text-sm text-on-coral lg:hidden">
            {unread}
          </span>
        )}
      </button>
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
            current.mesh?.typing();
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
