# Bluetooth LE spike

Status: research plus a scan-only prototype. Nothing here transfers data yet.
The rest is **BLOCKED: needs two devices to test**.

## What exists

`desktop/src-tauri/src/bluetooth.rs` uses `btleplug` 0.11 to scan for devices
advertising the Bloop service UUID and returns their id, name and RSSI. It
compiles (`cargo check`) but is not wired to the UI and has not been run
against real hardware.

| Item | UUID |
|---|---|
| Service | `b1000001-7a3e-4c1d-9f2b-5e6ab1000001` |
| Control characteristic | `b1000002-7a3e-4c1d-9f2b-5e6ab1000001` |
| Data characteristic | `b1000003-7a3e-4c1d-9f2b-5e6ab1000001` |

These UUIDs are placeholders picked for the spike. They are random 128-bit values, not registered.

## Central vs peripheral

`btleplug` is **central only**: it can scan and connect, but it cannot
advertise or host a GATT server. Pairing two Bloop devices needs one side to be
a peripheral, so that is the hard part.

| Platform | Peripheral (advertise + GATT server) options |
|---|---|
| Windows 10/11 | WinRT `Windows.Devices.Bluetooth.Advertisement.BluetoothLEAdvertisementPublisher` and `GattServiceProvider`, reachable from Rust through the `windows` crate. Works for apps without a special driver. Some adapters don't support the peripheral role; check `BluetoothAdapter.IsPeripheralRoleSupported`. |
| macOS | CoreBluetooth `CBPeripheralManager`. Rust access through `objc2-core-bluetooth`, or a small Swift shim. Needs the `NSBluetoothAlwaysUsageDescription` entry in `Info.plist`. Background advertising is limited. |
| Linux | BlueZ over D-Bus: the `bluer` crate (official BlueZ bindings) supports GATT server and advertising. Needs BlueZ 5.5x or newer and permission to use the system bus. |
| Android | `BluetoothLeAdvertiser` plus `BluetoothGattServer`, via a Tauri mobile plugin written in Kotlin. |
| iOS | CoreBluetooth peripheral mode works, but only while the app is in the foreground. Advertised service UUIDs are hidden in the background. |
| Browsers | Web Bluetooth is central only, is missing from Safari and Firefox, and can't advertise. A PWA can't take part as a peripheral. |

So a Bluetooth path would be desktop and mobile app only. The web app can't offer it.

## Planned GATT layout

One service, two characteristics:

- **Control** (write + notify). Carries small framed messages: the PAKE
  messages (SPAKE2 in each direction), the key-confirmation hello, then
  transfer metadata (file name, size, hash) and acks.
- **Data** (write without response + notify). Carries encrypted file chunks.

Framing: each message gets a 1-byte type and a 2-byte sequence number, and a message
larger than one ATT write is split across writes. The negotiated ATT MTU
(up to 517; often 185 on Windows and iOS) minus 3 bytes of header gives the usable payload.
A safe default is 180-byte chunks. Chunks are encrypted with the key derived from the PAKE, the same
as the WebRTC data channel, so the same room-code words are needed to pair.

PAKE over BLE: the advertisement carries only the service UUID, no secrets and no
nameplate. Devices connect, run the same three-step PAKE exchange through the Control
characteristic, and drop the link if the key-confirmation fails. The nameplate (or a hash of
it) can go in the scan response so a device only connects to the right peer.

Alternative that avoids most of the throughput limits: use BLE only to
exchange the PAKE message and an encrypted WebRTC offer or answer, the same as the offline QR
pairing (T7), then move the data over Wi-Fi/WebRTC. This needs a shared network though, so it
doesn't help when there isn't one.

## Expected speed

These are estimates from public numbers, not measurements.

| Mode | Throughput |
|---|---|
| BLE 4.x, 1M PHY, small MTU | about 5-20 KB/s |
| BLE 5, 2M PHY, large MTU, data length extension | about 100-200 KB/s in practice (the 2 Mbit/s PHY caps at ~170 KB/s of payload) |
| Windows/macOS central with default connection interval | often at the low end, about 30-60 KB/s |

A 5 MB file would take roughly 30 s to a few minutes. Anything over about 50 MB is impractical.
Bluetooth Classic (RFCOMM) is faster, but there is no cross-platform story and no Rust crate for it
that works on all platforms. Wi-Fi Direct is not covered here.

## Not done

- Peripheral role on any platform.
- GATT connect, service discovery, MTU negotiation, chunking and PAKE.
- Any UI.
- Testing on hardware.
