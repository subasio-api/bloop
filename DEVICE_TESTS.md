# 0.6.0 device tests

Run on `v0.6.0-rc.1` (commit `71161ed`). The owner reported on 26 December 2026 that
all of them passed on Mac, Windows and iPhone, with real 0.4.2 and on a copy of the
0.4.2 data. 0.6.0 differs from that commit only in its version number and wording.
Android has not been tried.
Real Bloop 0.4.2 stays installed.
Test builds are named "Bloop RC" and keep their own data.
Compare files by hash, not by eye:
Mac `shasum -a 256 FILE`, Windows `Get-FileHash FILE`.

Samples: a small text file, a file of 2 GB or more, a folder of 1,000+ small
files, a nested mixed folder.

## Mac and Windows (both on Bloop RC)
- [x] Pair by short code on the same Wi-Fi in under 30 seconds.
- [x] Pair again with the PC on a phone hotspot.
- [x] Three wrong codes end the pairing with a clear message.
- [x] Send all samples Mac to Windows: hashes match, dates kept.
- [x] Send all samples Windows to Mac: hashes match, dates kept.
- [x] Pause and resume the large file.
- [x] Wi-Fi off and on mid-transfer: it continues from where it was.
- [x] Close the Mac lid mid-transfer, reopen: continues or says why.
- [x] Quit and reopen the receiver mid-transfer.
- [x] Cancel from sender, then receiver: stays cancelled, no `.part` files.
- [x] Send a name that already exists: both kept.
- [x] Send while the other computer is off, then start it: it arrives.
- [x] Trusted friend, holding on, no answer for 60 s: held. Keep, then Delete.
- [x] The same, with the PC as "My device" and a program (a script marked executable) from the Mac to
      a second Mac account or back: held, saved, and it still runs. Files keep their dates.
- [x] Trusted friend's settings show no Message, Interact or clipboard switch, and
      Settings lists no modules.
- [x] Quit while files are being held: Bloop asks first.
- [x] Turn Offline only on and off after a held transfer: it works at once.
- [x] Double-click Keep on held files: saved once, nothing lost.
- [x] Note and reply both ways. History "Send again" works.

## iPhone (Home Screen web app)
Use `https://subasio-api.github.io/bloop/`. Phones paired at an earlier test address
must be paired once more.
- [x] The QR code under "Connect a phone" opens that address.
- [x] Add to Home Screen, then pair inside it in under 60 seconds.
- [x] Send 20 photos and one video of 1 GB or more to the Mac.
- [x] Receive a photo from the Mac and save it to Photos.
- [x] Repeat one send each way with the Windows PC.
- [x] Lock mid-transfer, unlock: continues without starting over.
- [x] Cancel from each side leaves nothing behind.
- [x] Restart the phone: still paired.
- [x] One send on mobile data, then one receive.
- [x] Turn on airplane mode and open Bloop: it opens and says it is offline.
- [x] A large send over a slow relay says so and suggests the same Wi-Fi.

## With real 0.4.2 (add by device code, not short code)
- [x] Mac 0.4.2 to Windows RC, large file and folder.
- [x] Windows RC to Mac 0.4.2.
- [x] Windows 0.4.2 to Mac RC.
- [x] Mac RC to Windows 0.4.2.
- [x] Cancel once in each pairing.
- [x] Afterwards, remove the RC devices from the real 0.4.2 apps.

## Upgrade from 0.4.2, on a copy of the data (do last)
- [x] Saved devices, trust and settings survive.
- [x] History and queued sends survive.
- [x] A transfer to a previously saved device works.
- [x] The real Bloop opens afterwards exactly as before.

The in-app update from 0.4.2 cannot be tested until a signed release exists.

# 0.7.0 device tests

Not run yet. The automated checks use stand-ins or one computer, so every line here
is open. Use a test build with its own data, and a phone added to the Home Screen.

## Bloop Message on the iPhone
- [ ] Off at first. Turn it on, allow one computer, and make the phone a trusted friend there.
- [ ] Text and a reply both ways. Close Bloop on the computer, write, open it: delivered.
- [ ] A photo and a large file both ways, inside the messages.
- [ ] Record a voice note: iOS asks for the microphone once. It plays on the Mac and the PC
      while it is still being spoken. A voice note from Android plays on the iPhone.
- [ ] Do not allow the microphone: a clear sentence, and writing works.
- [ ] Lock the phone or take a call while recording: what was said is kept, the orange dot goes.
- [ ] Turn on "Show when a message waits" on the phone and "Let phones know" on the computer.
      Close Bloop on the phone, write to it: one notice with no name or words. Tap it: Bloop opens.
- [ ] Turn it off on either side: no more notices.
- [ ] Restart the phone: the messages are still there.
- [ ] The keyboard does not hide the field. VoiceOver reads the messages and buttons.

## Mac signing
- [ ] `docs/mac-signing.md`, the permission across two updates.

# 1.1.0 device tests: Reach

Not run yet. The automated checks use a stand-in passkey, and one Mac. Every line here
needs the real thing. Use a test build with its own data.

## iPhone to Mac
- [ ] Mac: Reach, Allow beside the iPhone. iPhone: Reach, open the Mac, Set up. Face ID asks once.
- [ ] Unlock with Face ID. `echo hello` runs at once. `rm` of a test file asks for Face ID again.
- [ ] Terminal: Face ID, then type `top`, leave with q. Turn the phone: it fits again.
- [ ] Start `sleep 60; echo done`, lock the phone, come back: the rest is there once.
- [ ] Windows: open one and tap in it.
- [ ] Leave it for 15 minutes: it is locked. Restart Bloop on the Mac: still allowed, and locked.
- [ ] Stop with the shortcut: the phone says that nothing is allowed.

## The model, on the Mac
- [ ] Ask without a model: size, free space and license are shown before anything is downloaded.
- [ ] "Open Calculator", "Which files here are the largest?", "Rename all .jpeg to .jpg". Undo the last one.
- [ ] On its own: something that needs a yes is listed at the end and was not done.

## iPhone to Windows
- [ ] The same as above with PowerShell. The terminal is the real one, with colors.
- [ ] The model asks before every command that changes something.

## Computer to computer
- [ ] Mac to Windows: Allow on the PC, open it on the Mac, Touch ID or password.
- [ ] Windows to Mac: Windows Hello.
- [ ] A computer with 1.0.3: the page says to update it.

## The whole screen, Windows to Windows (1.2.0)
Run on one PC only so far, with one Bloop as both ends.
- [ ] PC 1: Reach, Details beside PC 2, read the warning, Allow the whole screen. PC 2: open PC 1, unlock with Windows Hello, Connect. Try Automatic, Game and Sharp.
- [ ] Sound, copy and paste both ways, a second screen, a dropped file, and a large file sent beside it.
- [ ] A file of 1 GB on a cable, Wi-Fi, a campus network and a phone hotspot. Write down the MB/s and what the line gives in a speed test.
- [ ] Move the mouse at PC 1 while PC 2 holds a key: it goes up at once, PC 2 says so, and goes on after 3 seconds.
- [ ] Ctrl+Alt+Shift+K at PC 1, and at PC 2. Pull the network cable while a key is held.
- [ ] An administrator prompt and the sign-in screen at PC 1: PC 2 says what it can't do.
- [ ] Two screens scaled differently at PC 1: the pointer lands where one points.
- [ ] A game with the mouse locked, for half an hour, with a cable and on Wi-Fi.

# 1.2.0 device tests: chat, groups and voice

Not run yet on two real computers or a real phone. Use headphones for the first call.

## Two computers
- [ ] Write, react, edit, delete. Close Bloop on one, write, open it: it arrives.
- [ ] A group of three. Remove one: they get nothing new and are told so.
- [ ] A computer with 1.0.3: a reaction arrives there as plain words, and a call still works.
- [ ] Voice room: join on both, leave on one, the other stays. Without headphones: no echo.
- [ ] Change the microphone and speakers while talking. Pull the headset out and in.
- [ ] Push to talk while a game is in front, on Windows and on the Mac.
- [ ] Show a window in a room of three: both others see it, and one who joins later. Somebody else shows one: the first ends.
- [ ] Two hours in a room: the voice has no growing delay.

- [ ] Talk while the other side sends a file of 1 GB: the voice stays clear. Then the same on weak Wi-Fi.
- [ ] Turn Calls off in Settings while talking: the call ends on both sides.
- [ ] A large file on battery: neither computer goes to sleep before it is through. Afterwards both may.
- [ ] Ask Reach's helper, on Windows, for something that only looks: it runs. Ask for a browser's saved passwords: refused.

## iPhone
- [ ] Talk, record a voice note, watch a window and show a pairing code without touching the phone for
      two minutes: the screen stays on. Afterwards it goes dark as usual.
- [ ] Open a conversation with thousands of messages and type: no letter comes late.
- [ ] Send 50 photos: the computer gets them all, and the number on the phone is what really arrived.
- [ ] Read and write in a group. Leave it.
- [ ] Join the voice room through a computer inside. That computer leaves: the phone says so.
