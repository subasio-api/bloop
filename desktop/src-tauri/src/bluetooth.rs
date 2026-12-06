//! Bluetooth LE spike: scan for nearby devices advertising the Bloop service.
//!
//! Research only. The transfer path (GATT connect, PAKE, chunked data) is not
//! implemented because it needs two physical devices to test. See
//! `docs/bluetooth.md`.

use btleplug::api::{Central, CentralEvent, Manager as _, Peripheral as _, ScanFilter};
use btleplug::platform::Manager;
use futures::StreamExt;
use std::time::Duration;
use uuid::Uuid;

/// Advertised service UUID that marks a device as running Bloop.
pub const BLOOP_SERVICE: Uuid = Uuid::from_u128(0xb100_0001_7a3e_4c1d_9f2b_5e6a_b100_0001);
/// Control characteristic: PAKE messages and transfer metadata (write + notify).
pub const BLOOP_CONTROL: Uuid = Uuid::from_u128(0xb100_0002_7a3e_4c1d_9f2b_5e6a_b100_0001);
/// Data characteristic: file chunks (write without response + notify).
pub const BLOOP_DATA: Uuid = Uuid::from_u128(0xb100_0003_7a3e_4c1d_9f2b_5e6a_b100_0001);

/// A nearby device that advertised the Bloop service.
#[derive(Debug, Clone)]
pub struct NearbyDevice {
    pub id: String,
    pub name: Option<String>,
    pub rssi: Option<i16>,
}

/// Scan for `duration` and return every device advertising [`BLOOP_SERVICE`].
pub async fn scan(duration: Duration) -> Result<Vec<NearbyDevice>, btleplug::Error> {
    let manager = Manager::new().await?;
    let adapter = manager
        .adapters()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| btleplug::Error::Other("no Bluetooth adapter".into()))?;

    let mut events = adapter.events().await?;
    adapter
        .start_scan(ScanFilter {
            services: vec![BLOOP_SERVICE],
        })
        .await?;

    let mut found: Vec<NearbyDevice> = Vec::new();
    let deadline = tokio::time::sleep(duration);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            _ = &mut deadline => break,
            event = events.next() => {
                let Some(event) = event else { break };
                if let CentralEvent::DeviceDiscovered(id) | CentralEvent::DeviceUpdated(id) = event {
                    let Ok(peripheral) = adapter.peripheral(&id).await else { continue };
                    let Ok(Some(props)) = peripheral.properties().await else { continue };
                    // Some platforms ignore the scan filter, so check again.
                    if !props.services.contains(&BLOOP_SERVICE) {
                        continue;
                    }
                    let device = NearbyDevice {
                        id: id.to_string(),
                        name: props.local_name,
                        rssi: props.rssi,
                    };
                    match found.iter_mut().find(|d| d.id == device.id) {
                        Some(existing) => *existing = device,
                        None => found.push(device),
                    }
                }
            }
        }
    }

    adapter.stop_scan().await?;
    Ok(found)
}
