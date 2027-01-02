# Vendored code

`noq-proto` 1.7.0 (MIT or Apache-2.0, https://github.com/n0-computer/noq) is the part of iroh that
decides what is sent and what counts as received. It is the published crate with two limits
raised, because they cannot be set from outside. Each place says "Bloop:".

| Where | Was | Now | Why |
|---|---|---|---|
| `connection/spaces.rs`, `Dedup` | 129 packets | 4096 | A packet that came later than 129 others was thrown away as if it had come twice. Mobile networks and busy Wi-Fi do that all the time: 300 Mbit/s carried 12 MB/s, and carry 33 now. |
| `connection/assembler.rs`, `MAX_CHUNKS` | 1024 | 8192 | The connection ended when a fast, long line lost a lot. What a stream may hold is still limited by its window. |

Its benches and lock file are left out, and the tests of `Dedup` fit the new size. They run with

```sh
cp -r vendor/noq-proto /tmp/noq-proto && cd /tmp/noq-proto && cargo test --lib
```

`crates/protocol/tests/speed.rs` fails without either change. For a new version of iroh, take the same
version of `noq-proto` (`cargo tree -i noq-proto`), make both changes again, and run both.
