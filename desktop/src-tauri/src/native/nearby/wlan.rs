//! Windows' Wi-Fi through the Native Wifi API (`wlanapi.dll`): read the connected profile, save
//! a temporary WPA2 profile for the Nearby network and connect, reconnect a saved profile, and
//! delete the temporary one. The password goes straight to the system in the profile XML, never
//! to a file. The first Wi-Fi adapter is used.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_INVALID_STATE, ERROR_NOT_FOUND, HANDLE, WIN32_ERROR};
use windows::Win32::NetworkManagement::WiFi::{
    WLAN_CONNECTION_ATTRIBUTES, WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST, WlanCloseHandle, WlanConnect,
    WlanDeleteProfile, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface, WlanSetProfile,
    dot11_BSS_type_infrastructure, wlan_connection_mode_profile, wlan_interface_state_connected,
    wlan_intf_opcode_current_connection,
};
use windows::core::{GUID, HSTRING, PCWSTR};

use super::station::Station;

/// How long a join or rejoin may take (association, then the address from DHCP is the app's wait).
const CONNECT_WAIT: Duration = Duration::from_secs(20);

pub struct Wlan;

/// An open client handle and the adapter it uses; closed on drop.
struct Client {
    handle: HANDLE,
    adapter: GUID,
}

fn check(code: u32, what: &str) -> Result<(), String> {
    match WIN32_ERROR(code) {
        e if e.is_ok() => Ok(()),
        e => Err(format!("Wi-Fi: {what} failed: {}", windows::core::Error::from(e.to_hresult()).message())),
    }
}

impl Client {
    fn open() -> Result<Self, String> {
        let (mut version, mut handle) = (0u32, HANDLE::default());
        // SAFETY: both out-pointers are valid locals.
        check(unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) }, "opening Wi-Fi")?;
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        // SAFETY: `handle` is open; the list is freed below.
        let listed = check(unsafe { WlanEnumInterfaces(handle, None, &mut list) }, "listing Wi-Fi adapters");
        // Owns the handle from here, so every early return closes it.
        let mut client = Self { handle, adapter: GUID::zeroed() };
        listed?;
        // SAFETY: the API filled `list`; `InterfaceInfo` holds `dwNumberOfItems` entries.
        let adapter = unsafe {
            let first = ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0].InterfaceGuid);
            WlanFreeMemory(list as *const c_void);
            first
        };
        client.adapter = adapter.ok_or_else(|| "Wi-Fi: this PC has no Wi-Fi adapter".to_owned())?;
        Ok(client)
    }

    /// The connected profile's name, if connected.
    fn connected(&self) -> Result<Option<String>, String> {
        let (mut size, mut data) = (0u32, std::ptr::null_mut::<c_void>());
        // SAFETY: valid handle, adapter and out-pointers; `data` is freed below.
        let code = unsafe {
            WlanQueryInterface(self.handle, &self.adapter, wlan_intf_opcode_current_connection, None, &mut size, &mut data, None)
        };
        // Not connected: the adapter is in no state to report a connection.
        if [ERROR_NOT_FOUND, ERROR_INVALID_STATE].contains(&WIN32_ERROR(code)) {
            return Ok(None);
        }
        check(code, "reading the current network")?;
        // SAFETY: for this opcode the API returns a WLAN_CONNECTION_ATTRIBUTES.
        let name = unsafe {
            let attrs = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
            let connected = attrs.isState == wlan_interface_state_connected;
            let raw = &attrs.strProfileName;
            let name = String::from_utf16_lossy(&raw[..raw.iter().position(|&c| c == 0).unwrap_or(raw.len())]);
            WlanFreeMemory(data);
            connected.then_some(name)
        };
        Ok(name)
    }

    fn connect(&self, profile: &str) -> Result<(), String> {
        let name = HSTRING::from(profile);
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(name.as_ptr()),
            pDot11Ssid: std::ptr::null_mut(),
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: 0,
        };
        // SAFETY: `params` and the name it points to live across the call.
        check(unsafe { WlanConnect(self.handle, &self.adapter, &params, None) }, "connecting")?;
        let deadline = Instant::now() + CONNECT_WAIT;
        while Instant::now() < deadline {
            if self.connected()?.as_deref() == Some(profile) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Err(format!("Wi-Fi: {profile} did not connect in time"))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: opened in `open`, closed once.
        unsafe { WlanCloseHandle(self.handle, None) };
    }
}

impl Station for Wlan {
    fn current(&mut self) -> Result<Option<String>, String> {
        Client::open()?.connected()
    }

    fn join(&mut self, ssid: &str, password: &str) -> Result<(), String> {
        let client = Client::open()?;
        let xml = HSTRING::from(profile_xml(ssid, password));
        let mut reason = 0u32;
        // SAFETY: the XML lives across the call; overwrite an older profile of the same name.
        let code = unsafe { WlanSetProfile(client.handle, &client.adapter, 0, &xml, PCWSTR::null(), true, None, &mut reason) };
        check(code, &format!("saving the Nearby network (reason {reason})"))?;
        client.connect(ssid)
    }

    fn rejoin(&mut self, profile: &str) -> Result<(), String> {
        Client::open()?.connect(profile)
    }

    fn forget(&mut self, ssid: &str) -> Result<(), String> {
        let client = Client::open()?;
        // SAFETY: valid handle and adapter; the name lives across the call.
        let code = unsafe { WlanDeleteProfile(client.handle, &client.adapter, &HSTRING::from(ssid), None) };
        if WIN32_ERROR(code) == ERROR_NOT_FOUND {
            return Ok(());
        }
        check(code, "forgetting the Nearby network")
    }
}

/// A WPA2-Personal (AES) profile that connects only when asked, never by itself.
pub(super) fn profile_xml(ssid: &str, password: &str) -> String {
    let hex: String = ssid.bytes().map(|b| format!("{b:02X}")).collect();
    let (name, key) = (escape(ssid), escape(password));
    format!(
        r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
<name>{name}</name>
<SSIDConfig><SSID><hex>{hex}</hex><name>{name}</name></SSID></SSIDConfig>
<connectionType>ESS</connectionType>
<connectionMode>manual</connectionMode>
<MSM><security>
<authEncryption><authentication>WPA2PSK</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption>
<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{key}</keyMaterial></sharedKey>
</security></MSM>
</WLANProfile>"#
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}
