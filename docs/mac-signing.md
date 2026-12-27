# One signing certificate for the Mac app

macOS remembers a permission, such as the microphone or screen recording, for
the app's name together with who signed it. A build signed ad hoc (`-`) has no
"who", so each update looks like a different app and macOS asks again. One
certificate, used for every build, is meant to fix that. It is free, made on
your own Mac and not known to Apple, so the warning at the first open stays.

Fill this in as you go, and keep it with the backup rather than in the
repository.

| | |
|---|---|
| Made on (date, Mac) | |
| Fingerprint (`sh scripts/mac-signing.sh identity`) | |
| Where the backup file is | |
| Where its passphrase is (password manager entry) | |
| Ends (20 years after it was made) | |

## 1. Make it, once

```sh
sh scripts/mac-signing.sh setup "/Volumes/YOUR-USB-STICK/bloop-signing.backup"
```

- The private key goes to your login keychain, where only `codesign` may use it
  and nothing can export it, and to the backup file, locked with a passphrase
  you type.
- The script refuses a backup inside this repository. Never copy the key, the
  backup or the passphrase into it, into a chat or into GitHub.
- Copy the backup to a second place. Losing both the keychain and the backup
  means a new certificate, and every Mac is asked for its permissions once more.

On another Mac: `sh scripts/mac-signing.sh restore <backup file>`.

## 2. Sign with it

```sh
sh scripts/mac-signing.sh build --config src-tauri/test.conf.json
```

This is a test build with its own name; set `BLOOP_DATA_NAME` so that it has its
own data as well. The first time, macOS asks whether `codesign` may use the key:
choose Always Allow. `npm run ship` uses the same certificate and stops without
it. `signingIdentity` in `src-tauri/tauri.conf.json` stays `-`, for people who
build Bloop without the certificate; the script puts the real one in its place.

To see who signed a build:

```sh
codesign -d -r- "PATH/TO/THE.app"
```

It must name `certificate leaf = H"…"` with your fingerprint, never `cdhash`.

## 3. Test a permission across two updates

Needed before Stage 8, on macOS Sequoia or later, by a person. It uses a tiny
app of its own and does not touch Bloop.

```sh
sh scripts/mac-permission/try.sh 1      # allow it in System Settings
sh scripts/mac-permission/try.sh 2      # the first update
sh scripts/mac-permission/try.sh 3      # the second update
sh scripts/mac-permission/try.sh done   # removes the app and its permission
```

| Step | Expected | Seen | macOS version, date |
|---|---|---|---|
| 1, after allowing it | allowed | | |
| 2, without asking again | allowed | | |
| 3, without asking again | allowed | | |

macOS Sequoia also asks from time to time whether an app may go on recording the
screen, whoever signed it. That is not a failure of this test.

If step 2 or 3 asks again, do not ship. Compare the output of
`codesign -d -r-` for both builds: it must be the same.

`sh scripts/mac-signing-test.sh` checks the scripts themselves in a keychain it
makes and removes again. It says nothing about permissions.
