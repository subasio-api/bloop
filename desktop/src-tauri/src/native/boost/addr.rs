//! Which addresses LAN Boost listens on: this computer's address on its own Nearby network (the
//! Wi-Fi Direct access point), and its address on the local network it shares with the phone
//! (works where the Wi-Fi lets devices see each other; eduroam and most guest networks don't).
//! Never every interface, never a public or loopback address: a listener is bound to one
//! private address, so nothing outside those two networks can reach it.

use std::net::Ipv4Addr;

/// The address Windows gives its own hotspot or Wi-Fi Direct group when no other is set.
pub const HOTSPOT_ADDRESS: Ipv4Addr = Ipv4Addr::new(192, 168, 137, 1);

/// One network adapter, as the system lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub description: String,
    pub up: bool,
    /// It has a default gateway: it is on a network that goes somewhere (the LAN).
    pub gateway: bool,
    pub addrs: Vec<Ipv4Addr>,
}

/// Where Boost listens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
    /// On the Nearby network.
    pub nearby: Option<Ipv4Addr>,
    /// On the shared local network.
    pub lan: Option<Ipv4Addr>,
}

/// Picks the Nearby and LAN addresses from `adapters`.
pub fn pick(adapters: &[Adapter]) -> Picked {
    let up = || adapters.iter().filter(|a| a.up);
    let direct = |a: &&Adapter| a.description.to_ascii_lowercase().contains("wi-fi direct");
    let nearby = up()
        .filter(direct)
        .flat_map(|a| a.addrs.iter().copied())
        .find(|ip| ip.is_private())
        .or_else(|| up().flat_map(|a| a.addrs.iter().copied()).find(|ip| *ip == HOTSPOT_ADDRESS));
    let lan = up()
        .filter(|a| a.gateway && !direct(a))
        .flat_map(|a| a.addrs.iter().copied())
        .find(|ip| ip.is_private() && Some(*ip) != nearby);
    Picked { nearby, lan }
}

/// This system's adapters.
#[cfg(windows)]
pub fn adapters() -> Vec<Adapter> {
    windows_adapters::list()
}

/// Elsewhere only the LAN address, found from the route to a documentation address (nothing
/// is sent: connecting a UDP socket only picks the interface).
#[cfg(not(windows))]
pub fn adapters() -> Vec<Adapter> {
    let found = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9").and_then(|()| s.local_addr()));
    match found {
        Ok(std::net::SocketAddr::V4(addr)) => {
            vec![Adapter { description: String::new(), up: true, gateway: true, addrs: vec![*addr.ip()] }]
        }
        _ => Vec::new(),
    }
}

#[cfg(windows)]
mod windows_adapters {
    use std::net::Ipv4Addr;

    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
    use windows::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
        IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    use super::Adapter;

    pub fn list() -> Vec<Adapter> {
        let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut size: u32 = 16 * 1024;
        for _ in 0..4 {
            // u64s, so the list is aligned for the structures written into it.
            let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
            let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            // SAFETY: `buffer` holds `size` writable bytes, aligned for the structure.
            let code = unsafe { GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(first), &mut size) };
            if code == ERROR_BUFFER_OVERFLOW.0 {
                continue;
            }
            if code != ERROR_SUCCESS.0 {
                return Vec::new();
            }
            // SAFETY: on success the buffer holds a linked list the call wrote, alive with `buffer`.
            return unsafe { read(first) };
        }
        Vec::new()
    }

    /// SAFETY: `adapter` is the head of a list written by `GetAdaptersAddresses`.
    unsafe fn read(mut adapter: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<Adapter> {
        let mut found = Vec::new();
        while let Some(a) = unsafe { adapter.as_ref() } {
            let description = unsafe { a.Description.to_string() }.unwrap_or_default();
            let mut addrs = Vec::new();
            let mut unicast = a.FirstUnicastAddress;
            while let Some(u) = unsafe { unicast.as_ref() } {
                let sockaddr = u.Address.lpSockaddr;
                if !sockaddr.is_null() && unsafe { (*sockaddr).sa_family } == AF_INET {
                    let v4 = unsafe { &*sockaddr.cast::<SOCKADDR_IN>() };
                    addrs.push(Ipv4Addr::from(u32::from_be(unsafe { v4.sin_addr.S_un.S_addr })));
                }
                unicast = u.Next;
            }
            let gateway = !a.FirstGatewayAddress.is_null();
            found.push(Adapter { description, up: a.OperStatus == IfOperStatusUp, gateway, addrs });
            adapter = a.Next;
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(description: &str, gateway: bool, addrs: &[[u8; 4]]) -> Adapter {
        Adapter { description: description.into(), up: true, gateway, addrs: addrs.iter().map(|a| Ipv4Addr::from(*a)).collect() }
    }

    #[test]
    fn the_wifi_direct_adapter_is_nearby_and_the_gateway_one_is_lan() {
        let list = [
            adapter("Intel(R) Wi-Fi 6E AX211", true, &[[10, 20, 30, 40]]),
            adapter("Microsoft Wi-Fi Direct Virtual Adapter #2", false, &[[192, 168, 137, 1]]),
            adapter("Hyper-V Virtual Ethernet Adapter", false, &[[172, 30, 0, 1]]),
        ];
        assert_eq!(pick(&list), Picked { nearby: Some(Ipv4Addr::new(192, 168, 137, 1)), lan: Some(Ipv4Addr::new(10, 20, 30, 40)) });
    }

    #[test]
    fn never_a_public_loopback_or_down_address() {
        let mut down = adapter("Microsoft Wi-Fi Direct Virtual Adapter", false, &[[192, 168, 137, 1]]);
        down.up = false;
        let list = [
            adapter("Ethernet", true, &[[8, 8, 8, 8]]),
            adapter("Loopback Pseudo-Interface 1", false, &[[127, 0, 0, 1]]),
            down,
            adapter("Wi-Fi", true, &[[169, 254, 3, 4], [0, 0, 0, 0]]),
        ];
        assert_eq!(pick(&list), Picked::default());
    }

    #[test]
    fn the_hotspot_address_counts_as_nearby_when_the_adapter_has_another_name() {
        let list = [adapter("Local Area Connection* 12", false, &[[192, 168, 137, 1]])];
        assert_eq!(pick(&list).nearby, Some(HOTSPOT_ADDRESS));
        assert_eq!(pick(&list).lan, None);
    }
}
