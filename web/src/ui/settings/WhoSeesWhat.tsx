/** The privacy page: for each service a connection can touch, what it can and can't see. */
const SERVICES: { name: string; sees: string }[] = [
  {
    name: 'Nostr relays and BitTorrent trackers (introductions)',
    sees: 'Public servers that run by volunteers. They see your internet address, when you connected, and sealed messages under random-looking ids. They can’t read them, and they never see your room code, names or files.',
  },
  {
    name: 'Relays (when a direct connection isn’t possible)',
    sees: 'They pass along encrypted data. They see your internet address, the time and how much moved, never what it is.',
  },
  {
    name: 'The BitTorrent network (DHT)',
    sees: 'Contacts find each other through encrypted records that change every day. Nodes see that something was stored, not by whom or for whom.',
  },
  {
    name: 'STUN servers',
    sees: 'Browsers ask one to learn their public address. It sees that address and nothing else.',
  },
  {
    name: 'Tor (Private mode, desktop app)',
    sees: 'Tor nodes see that Tor is in use. No single one sees both you and who you talk to.',
  },
  {
    name: 'People you send to',
    sees: 'They see what you send and, on a direct connection, your internet address. Untrusted people only reach you over Tor or Nearby.',
  },
  {
    name: 'bloop’s backup helper server',
    sees: 'Still used as a backup while it is being retired. It sees what a relay sees and keeps no files, messages or contacts.',
  },
];

export function WhoSeesWhat() {
  return (
    <>
      <h3 className="mt-2 text-[13px] font-bold">Who can see what</h3>
      <p className="text-[13px]">
        Everything is encrypted on your device before it leaves, so none of these can read your
        files, names, messages or room code. bloop runs no server that needs an account.
      </p>
      <dl className="flex flex-col gap-2 text-[13px]" data-testid="who-sees-what">
        {SERVICES.map((s) => (
          <div key={s.name}>
            <dt className="font-medium">{s.name}</dt>
            <dd className="text-muted">{s.sees}</dd>
          </div>
        ))}
      </dl>
    </>
  );
}
