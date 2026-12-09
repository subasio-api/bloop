//! Windows' Wi-Fi Direct legacy access point: an autonomous group owner that any device can join
//! with a plain name and password, as if it were a router. It cannot run while Windows' Mobile
//! Hotspot is on (the system then refuses to start it, and that refusal is reported as is).

use std::time::{Duration, Instant};

use windows::Devices::WiFiDirect::{WiFiDirectAdvertisementPublisher, WiFiDirectAdvertisementPublisherStatus as Status};
use windows::Security::Credentials::PasswordCredential;
use windows::core::HSTRING;

use super::{AccessPoint, Credentials};

/// How long the system gets to say the network is broadcasting.
const START_WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct WifiDirect {
    publisher: Option<WiFiDirectAdvertisementPublisher>,
}

fn text(error: windows::core::Error) -> String {
    format!("Wi-Fi Direct: {}", error.message())
}

fn publisher_for(credentials: &Credentials) -> windows::core::Result<WiFiDirectAdvertisementPublisher> {
    let publisher = WiFiDirectAdvertisementPublisher::new()?;
    let advertisement = publisher.Advertisement()?;
    advertisement.SetIsAutonomousGroupOwnerEnabled(true)?;
    let legacy = advertisement.LegacySettings()?;
    legacy.SetIsEnabled(true)?;
    legacy.SetSsid(&HSTRING::from(credentials.ssid()))?;
    let passphrase = PasswordCredential::new()?;
    passphrase.SetPassword(&HSTRING::from(credentials.password()))?;
    legacy.SetPassphrase(&passphrase)?;
    Ok(publisher)
}

impl AccessPoint for WifiDirect {
    fn start(&mut self, credentials: &Credentials) -> Result<(), String> {
        let publisher = publisher_for(credentials).map_err(text)?;
        publisher.Start().map_err(text)?;
        let deadline = Instant::now() + START_WAIT;
        loop {
            match publisher.Status().map_err(text)? {
                Status::Started => {
                    self.publisher = Some(publisher);
                    return Ok(());
                }
                Status::Aborted => return Err("Wi-Fi Direct: the system aborted it (is Mobile Hotspot on?)".into()),
                _ if Instant::now() >= deadline => {
                    let _ = publisher.Stop();
                    return Err("Wi-Fi Direct: the network did not start in time".into());
                }
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    fn stop(&mut self) -> Result<(), String> {
        if let Some(publisher) = self.publisher.take() {
            publisher.Stop().map_err(text)?;
        }
        Ok(())
    }
}

impl Drop for WifiDirect {
    /// Quitting the app never leaves the network up.
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
