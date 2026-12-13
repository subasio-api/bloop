import { lazy, useEffect, useMemo, useRef, useState } from 'react';
import { AnimatePresence, useReducedMotion } from 'motion/react';
import { DndContext } from '@dnd-kit/core';
import { patch } from '../store.ts';
import { useSlice } from './useSlice.ts';
import { buildCards } from '../lib/people.ts';
import { geometry, place, rectOf } from '../lib/scene.ts';
import { isDefault } from '../lib/decor.ts';
import { starterItems } from '../lib/furniture.ts';
import { Cables, Floor } from './RoomParts.tsx';
import { current, useDevices } from './hooks.ts';
import { Optional } from './Optional.tsx';
import { DEVICE_PREFIX, isDevice, keyOf } from './people/ids.ts';
import { DoorCrowd } from './people/DoorCrowd.tsx';
import { PendingChip } from './people/PendingChip.tsx';
import { PersonDesk } from './people/PersonDesk.tsx';
import { Toolbar } from './people/Toolbar.tsx';
import { useDeskDrag } from './people/useDeskDrag.ts';
import { useMaxHeight, useWidth } from './people/useRoomSize.ts';
import { YouDesk } from './people/YouDesk.tsx';

// The decorate editor and the wallpapers are only fetched once someone uses them.
const DecorLayer = lazy(() => import('./decor/Layer.tsx'));
const Furniture = lazy(() => import('./decor/Furniture.tsx'));
const DecorEditor = lazy(() => import('./decor/Editor.tsx'));
// Games load the first time someone opens the menu or is challenged.
const Games = lazy(() => import('./games/Games.tsx'));

export function People() {
  const { peers, groups, renames, layout, sending, joinRequests } = useSlice(
    'peers',
    'groups',
    'renames',
    'layout',
    'sending',
    'joinRequests',
  );
  const devices = useDevices();
  const cards = buildCards(devices, groups, renames);
  const pending = Object.values(peers).filter((p) => p.state !== 'connected' && !p.held);
  // Connecting people stand at the door; one that stopped answering gets a card with Retry.
  const connecting = pending.filter((p) => !p.stalled);
  const stuck = pending.filter((p) => p.stalled);
  const keys = devices.map((d) => d.key);
  const [scene, sceneRef, width] = useWidth();
  const maxH = useMaxHeight();
  const geo = useMemo(
    () => (width ? geometry(width, cards.length, maxH) : undefined),
    [width, cards.length, maxH],
  );
  // A crowded desktop room scrolls in place, starting at your own desk (the bottom).
  const scroller = useRef<HTMLDivElement>(null);
  useEffect(() => {
    scroller.current?.scrollTo({ top: scroller.current.scrollHeight });
  }, [geo?.H]);
  // On a phone the whole room scrolls with the page: when a guest arrives, bring your own desk and the
  // ones beside it into view (the wall and door are the least needed rows).
  const guests = cards.length;
  const seen = useRef(0);
  useEffect(() => {
    if (geo?.phone && guests > seen.current) scene?.scrollIntoView({ block: 'end' });
    seen.current = guests;
  }, [guests, geo?.phone, scene]);
  const [expanded, setExpanded] = useState<string>();
  const { host, decor, roomDecor, reduceDecor, decorating, gaming, game } = useSlice(
    'host',
    'decor',
    'roomDecor',
    'reduceDecor',
    'decorating',
    'gaming',
    'game',
  );
  const calmMotion = useReducedMotion();
  const [stickerId, setStickerId] = useState<string>();
  // The host sees (and edits) their own style; everyone else sees what the host sent.
  const look = host ? decor : roomDecor;
  const calm = reduceDecor || !!calmMotion;
  const editing = host && decorating;

  // `cards` is rebuilt every render, so the layout is recomputed only when who is here, or where, changes.
  const who = cards.map((c) => `${c.id}:${keyOf(c)}`).join();
  const placed = useMemo(
    () =>
      geo
        ? place(
            geo,
            who
              .split(',')
              .filter(Boolean)
              .map((s) => {
                const [id, key] = s.split(':');
                return { id, spot: layout[key] };
              }),
          )
        : {},
    [geo, layout, who],
  );

  const { dragging, hover, armed, justDragged, shove, dnd } = useDeskDrag(cards, placed, geo, scene);

  // With nobody left there is nobody to play with: don't leave a finished game waiting for the next arrival.
  const alone = !cards.length;
  useEffect(() => {
    if (alone) patch({ game: undefined, gaming: false });
  }, [alone]);

  if (!cards.length && !pending.length && !joinRequests.length) return null;
  return (
    <section aria-label="People in this room" className="flex flex-col gap-3 lg:gap-2">
      <Toolbar keys={keys} many={cards.length > 1} />
      <DndContext {...dnd}>
        <div
          ref={scroller}
          className="rounded-xl lg:overflow-y-auto"
          style={{ maxHeight: maxH || undefined }}
        >
          <div
            ref={sceneRef}
            data-testid="scene"
            data-ring-color={look?.ring ?? 'cyan'}
            className="relative isolate w-full select-none overflow-hidden rounded-xl border border-edge"
            style={{
              height: geo?.H ?? 336,
              boxShadow: 'var(--elev)',
              ['--ring-color' as string]: `var(--c-${look?.ring ?? 'cyan'})`,
            }}
          >
            {geo && <Floor geo={geo} floor={look?.floor} />}
            {geo && (
              <Optional>
                <Furniture
                  geo={geo}
                  items={look?.items ?? starterItems(geo)}
                  desks={[geo.you, ...Object.values(placed)]}
                  editable={editing}
                  selected={stickerId}
                  onSelect={setStickerId}
                  onPlay={() => patch({ gaming: true })}
                  onChange={(items) => current.mesh?.messages.setDecor({ ...(look ?? decor), items })}
                />
              </Optional>
            )}
            {look && (!isDefault(look) || editing) && (
              <Optional>
                <DecorLayer
                  decor={look}
                  calm={calm}
                  editable={editing}
                  selected={stickerId}
                  onSelect={setStickerId}
                  onChange={(d) => current.mesh?.messages.setDecor(d)}
                />
              </Optional>
            )}
            {geo && (
              <>
                <Cables
                  geo={geo}
                  you={rectOf(geo, geo.you)}
                  desks={cards.flatMap((c) =>
                    placed[c.id]
                      ? [
                          {
                            id: c.id,
                            at: placed[c.id],
                            color: c.color,
                            busy: c.devices.some((d) => (sending[d.key] ?? 0) > 0),
                          },
                        ]
                      : [],
                  )}
                />
                <YouDesk geo={geo} />
                <DoorCrowd geo={geo} waiting={joinRequests} connecting={connecting} calm={calm} />
                <AnimatePresence>
                  {cards.map((c) => {
                    const p = placed[c.id];
                    return (
                      p && (
                        <PersonDesk
                          key={c.id}
                          card={c}
                          cards={cards}
                          at={p}
                          geo={geo}
                          dragging={dragging === c.id}
                          hovered={hover === c.id && dragging !== c.id}
                          armed={armed === c.id && dragging !== c.id}
                          expanded={expanded === c.id}
                          setExpanded={(on) => setExpanded(on ? c.id : undefined)}
                          justDragged={justDragged}
                          mergeMode={dragging !== undefined}
                          deviceDragging={
                            !!dragging &&
                            isDevice(dragging) &&
                            c.devices.some((d) => dragging === DEVICE_PREFIX + d.key)
                          }
                          onShove={(how) => shove(c, how)}
                        />
                      )
                    );
                  })}
                </AnimatePresence>
              </>
            )}
          </div>
        </div>
      </DndContext>

      {(gaming || game) && (
        <Optional>
          <Games />
        </Optional>
      )}

      {decorating && (
        <Optional>
          <DecorEditor
            host={host}
            geo={geo}
            desks={geo ? [geo.you, ...Object.values(placed)] : []}
            selected={stickerId}
            onSelect={setStickerId}
            onClose={() => patch({ decorating: false })}
          />
        </Optional>
      )}

      {stuck.length > 0 && (
        <div className="flex flex-wrap gap-3">
          <AnimatePresence>
            {stuck.map((p) => (
              <PendingChip key={p.id} peer={p} />
            ))}
          </AnimatePresence>
        </div>
      )}
    </section>
  );
}
