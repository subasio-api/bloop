import { useState } from 'react';
import { Files, MessageCircle, Users } from 'lucide-react';
import { useBloop } from '../../store.ts';

export type Tab = 'room' | 'files' | 'chat';

/** How many of `count` arrived since this section was last on screen. */
function useUnread(count: number, viewing: boolean) {
  const [seen, setSeen] = useState(0);
  if (seen !== count && (viewing || seen > count)) setSeen(count);
  return viewing ? 0 : Math.max(0, count - seen);
}

/** The phone's bottom bar: one section at a time, with what is new in the others. */
export function Tabs({ tab, onPick }: { tab: Tab; onPick: (tab: Tab) => void }) {
  const newFiles = useUnread(
    useBloop((s) => s.inbox.length + s.transferErrors.length),
    tab === 'files',
  );
  const newChat = useUnread(
    useBloop((s) => s.chat.filter((m) => m.from !== s.me?.key).length),
    tab === 'chat',
  );
  const invited = useBloop((s) => s.game?.phase === 'invited');
  return (
    <nav
      aria-label="Sections"
      className="flex shrink-0 border-t border-line bg-card pb-[env(safe-area-inset-bottom)] lg:hidden"
    >
      {(
        [
          ['room', 'Room', Users, invited ? 1 : 0],
          ['files', 'Files', Files, newFiles],
          ['chat', 'Chat', MessageCircle, newChat],
        ] as const
      ).map(([id, label, Icon, badge]) => (
        <button
          key={id}
          onClick={() => onPick(id)}
          aria-current={tab === id ? 'page' : undefined}
          className={`flex min-h-14 flex-1 items-center justify-center gap-2 border-t-2 text-sm font-bold ${tab === id ? 'border-violet text-text' : 'border-transparent text-muted'}`}
        >
          <Icon size={20} aria-hidden />
          {label}
          {badge > 0 && (
            <span className="rounded-full bg-coral px-1.5 text-xs text-on-coral">
              {badge}
              <span className="sr-only"> new</span>
            </span>
          )}
        </button>
      ))}
    </nav>
  );
}
