# 0.6.0-rc.1 device tests

Branch `codex/0.6.0-rc`. Write down the commit you tested: ________
Real Bloop 0.4.2 stays installed.
Test builds are named "Bloop RC" and keep their own data.
Compare files by hash, not by eye:
Mac `shasum -a 256 FILE`, Windows `Get-FileHash FILE`.

Samples: a small text file, a file of 2 GB or more, a folder of 1,000+ small
files, a nested mixed folder.

## Mac and Windows (both on Bloop RC)
- [ ] Pair by short code on the same Wi-Fi in under 30 seconds.
- [ ] Pair again with the PC on a phone hotspot.
- [ ] Three wrong codes end the pairing with a clear message.
- [ ] Send all samples Mac to Windows: hashes match, dates kept.
- [ ] Send all samples Windows to Mac: hashes match, dates kept.
- [ ] Pause and resume the large file.
- [ ] Wi-Fi off and on mid-transfer: it continues from where it was.
- [ ] Close the Mac lid mid-transfer, reopen: continues or says why.
- [ ] Quit and reopen the receiver mid-transfer.
- [ ] Cancel from sender, then receiver: stays cancelled, no `.part` files.
- [ ] Send a name that already exists: both kept.
- [ ] Send while the other computer is off, then start it: it arrives.
- [ ] Trusted friend, holding on, no answer for 60 s: held. Keep, then Delete.
- [ ] The same, with the PC as "My device" and a program (a script marked executable) from the Mac to
      a second Mac account or back: held, saved, and it still runs. Files keep their dates.
- [ ] Trusted friend's settings show no Message, Interact or clipboard switch, and
      Settings lists no modules.
- [ ] Quit while files are being held: Bloop asks first.
- [ ] Turn Offline only on and off after a held transfer: it works at once.
- [ ] Double-click Keep on held files: saved once, nothing lost.
- [ ] Note and reply both ways. History "Send again" works.

## iPhone (Home Screen web app)
Use `https://subasio-api.github.io/bloop/`. Phones paired at an earlier test address
must be paired once more.
- [ ] The QR code under "Connect a phone" opens that address.
- [ ] Add to Home Screen, then pair inside it in under 60 seconds.
- [ ] Send 20 photos and one video of 1 GB or more to the Mac.
- [ ] Receive a photo from the Mac and save it to Photos.
- [ ] Repeat one send each way with the Windows PC.
- [ ] Lock mid-transfer, unlock: continues without starting over.
- [ ] Cancel from each side leaves nothing behind.
- [ ] Restart the phone: still paired.
- [ ] One send on mobile data, then one receive.
- [ ] Turn on airplane mode and open Bloop: it opens and says it is offline.
- [ ] A large send over a slow relay says so and suggests the same Wi-Fi.

## With real 0.4.2 (add by device code, not short code)
- [ ] Mac 0.4.2 to Windows RC, large file and folder.
- [ ] Windows RC to Mac 0.4.2.
- [ ] Windows 0.4.2 to Mac RC.
- [ ] Mac RC to Windows 0.4.2.
- [ ] Cancel once in each pairing.
- [ ] Afterwards, remove the RC devices from the real 0.4.2 apps.

## Upgrade from 0.4.2, on a copy of the data (do last)
- [ ] Saved devices, trust and settings survive.
- [ ] History and queued sends survive.
- [ ] A transfer to a previously saved device works.
- [ ] The real Bloop opens afterwards exactly as before.

The in-app update from 0.4.2 cannot be tested until a signed release exists.
