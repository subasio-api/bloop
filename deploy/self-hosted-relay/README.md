# A Bloop relay on your own home server

Bloop connects devices directly whenever it can. When it cannot, for example
from mobile data to a strict network, it goes through a relay. The shared public
relays are free and slow. This folder runs your own on a Debian or other Linux
server that you already have. There is no account, no monthly cost and nothing
of Bloop's to pay for. You need a name for it, which can be a free one.

## What it can see

Everything that passes is encrypted between your two devices, and the relay has
no key: it cannot read files, names or messages. While it runs it does know
which devices connect, from which address, and how much they send. It writes none
of that down: metrics are off, only failures of the relay itself are logged,
and at most 1 MB of those is kept.

## Before you start

- **Docker with Compose 2** on the server: `docker compose version`. Building
  takes about 2 GB of memory once.
- **A public address.** Compare the address your router shows with the one a
  page such as <https://ifconfig.co> shows. If they differ, your provider shares
  one address between homes, and a relay at home works only over IPv6 or not at
  all.
- **A name** that points to that address, such as `relay.example.org`. If your
  address changes, use a dynamic DNS service; most routers can keep it current.
- **Ports** forwarded from your router to the server, and open in its firewall:

  | Port | What for |
  | --- | --- |
  | TCP 443 | The relay, and proving the name for its certificate |
  | TCP 80 | Devices find out whether a network lets them through |
  | UDP 7842 | Helps devices find a direct way instead |

  Nothing else on the server may use these. With `ufw`:
  `sudo ufw allow 80,443/tcp && sudo ufw allow 7842/udp`.

## Set it up

1. Copy this folder to the server and open `iroh-relay.toml`.
2. Change `hostname` and `contact`.
3. In Bloop on your computer, open **Settings → Relay**, type
   `https://` and your name, and press **Save relay**. Then copy the list under
   **Who may use your relay** and put it in the place of the `[access]` part.
   Everybody who is not on it is refused, so strangers cannot use your
   connection.
4. Start it:

   ```sh
   docker compose up -d --build
   ```

5. After a minute or two `docker compose ps` says `healthy`. From another
   network, such as your phone's, `https://your-name/healthz` opens.
6. On the phone, open **Your relay** at the end of Bloop's page and save the same
   address. Each device that should meet there needs it.

If your relay is off, Bloop uses the public ones until it is back.

## Keep it going

- **A new device:** copy the list again, then `docker compose restart`.
- **Something is wrong:** `docker compose logs`. It does not start without a
  settings file, a name of your own and at least one device, and says which one
  is missing.
- **Speed:** `bytes_per_second` is what one device may send. A relay sends out
  all it takes in, so keep it below what your home can upload.
- **Updates:** `docker compose build --pull && docker compose up -d` brings the
  current Debian. Change the version in `Dockerfile` when Bloop's notes say so.
- **Remove it:** `docker compose down -v`, and press **Clear** in Bloop.

Without Docker, `../../relay/` has the same for systemd. It also describes how
Bloop chooses between relays.

## What was checked

These settings, with only the ports and the certificate changed, were run by
iroh-relay 1.7.0 on a Mac: it started, the health check passed and failed when it
should, a device on the list was let in, one that was not was refused, no
metrics were offered, and the log stayed empty. `web/e2e/relay-pack.spec.ts`
checks what `start.sh` refuses.

Not tried yet: the container itself, a certificate from Let's Encrypt, and a
real home connection.
