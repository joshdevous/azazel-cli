//! Which peers may say who a client is. `X-Forwarded-For` and `X-Forwarded-Proto` are read only
//! when the TCP peer is a configured proxy: from anyone else they are a client's own claim.

use std::net::IpAddr;

use hyper::HeaderMap;

#[derive(Debug, Clone, Default)]
pub(crate) struct TrustedProxies(Vec<(IpAddr, u8)>);

impl TrustedProxies {
    /// Addresses (`10.0.0.2`) and ranges (`172.18.0.0/16`, `fd00::/8`).
    pub fn parse(items: &[String]) -> Result<TrustedProxies, String> {
        let mut nets = Vec::new();
        for item in items {
            let bad = || format!("`{item}` is not an address or a range such as 172.18.0.0/16");
            let (addr, bits) = match item.trim().split_once('/') {
                Some((addr, bits)) => (addr, Some(bits.parse::<u8>().map_err(|_| bad())?)),
                None => (item.trim(), None),
            };
            let addr = addr.parse::<IpAddr>().map_err(|_| bad())?.to_canonical();
            let most = if addr.is_ipv4() { 32 } else { 128 };
            let bits = bits.unwrap_or(most);
            if bits > most {
                return Err(bad());
            }
            nets.push((addr, bits));
        }
        Ok(TrustedProxies(nets))
    }

    /// Whether `ip` is a proxy of ours: the clients behind it are told apart by what it forwards.
    pub fn trusts(&self, ip: IpAddr) -> bool {
        self.contains(ip.to_canonical())
    }

    fn contains(&self, ip: IpAddr) -> bool {
        self.0.iter().any(|&(net, bits)| same_prefix(net, ip, bits))
    }

    /// The client's address, and whether it reached the proxy over https. From a peer that is not a
    /// proxy: the peer, and no. From one: the rightmost hop of `X-Forwarded-For` that is not itself
    /// a proxy, so that what a client put at the front of the list changes nothing.
    pub fn client(&self, peer: IpAddr, headers: &HeaderMap) -> (IpAddr, bool) {
        let peer = peer.to_canonical();
        if !self.contains(peer) {
            return (peer, false);
        }
        let values = |name: &str| -> Vec<String> {
            headers
                .get_all(name)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .flat_map(|value| value.split(','))
                .map(|hop| hop.trim().to_string())
                .collect()
        };
        let https = values("x-forwarded-proto")
            .last()
            .is_some_and(|proto| proto.eq_ignore_ascii_case("https"));
        let mut client = peer;
        for hop in values("x-forwarded-for").iter().rev() {
            // A hop that is not an address ends the walk: nothing past it can be believed.
            let Some(ip) = hop_address(hop) else { break };
            client = ip.to_canonical();
            if !self.contains(client) {
                break;
            }
        }
        (client, https)
    }
}

/// The address in a hop of `X-Forwarded-For`, which proxies write with a port (`1.2.3.4:5678`) or
/// in brackets (`[2001:db8::1]:443`).
fn hop_address(hop: &str) -> Option<IpAddr> {
    if let Ok(ip) = hop.parse::<IpAddr>() {
        return Some(ip);
    }
    if let Ok(socket) = hop.parse::<std::net::SocketAddr>() {
        return Some(socket.ip());
    }
    hop.strip_prefix('[')?.strip_suffix(']')?.parse().ok()
}

fn same_prefix(a: IpAddr, b: IpAddr, bits: u8) -> bool {
    let (a, b, width) = match (a, b) {
        (IpAddr::V4(a), IpAddr::V4(b)) => (u128::from(u32::from(a)), u128::from(u32::from(b)), 32),
        (IpAddr::V6(a), IpAddr::V6(b)) => (u128::from(a), u128::from(b), 128),
        _ => return false,
    };
    let host_bits = u32::from(width - bits.min(width));
    host_bits >= 128 || (a >> host_bits) == (b >> host_bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                hyper::header::HeaderName::from_bytes(name.as_bytes()).unwrap(),
                value.parse().unwrap(),
            );
        }
        map
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn the_headers_of_a_peer_that_is_not_a_proxy_are_ignored() {
        let proxies = TrustedProxies::parse(&["172.18.0.0/16".into()]).unwrap();
        let forged = headers(&[("x-forwarded-for", "9.9.9.9"), ("x-forwarded-proto", "https")]);
        assert_eq!(
            proxies.client(ip("203.0.113.5"), &forged),
            (ip("203.0.113.5"), false)
        );
        // No proxy configured: nobody is believed.
        let none = TrustedProxies::default();
        assert_eq!(none.client(ip("172.18.0.2"), &forged), (ip("172.18.0.2"), false));
    }

    #[test]
    fn a_hop_may_carry_a_port_or_brackets() {
        let proxies = TrustedProxies::parse(&["172.18.0.0/16".into()]).unwrap();
        for (hop, want) in [
            ("198.51.100.7:51234", "198.51.100.7"),
            ("[2001:db8::1]:443", "2001:db8::1"),
            ("[2001:db8::1]", "2001:db8::1"),
        ] {
            let chain = headers(&[("x-forwarded-for", hop)]);
            assert_eq!(proxies.client(ip("172.18.0.9"), &chain).0, ip(want), "{hop}");
        }
    }

    #[test]
    fn the_rightmost_hop_that_is_not_a_proxy_is_the_client() {
        let proxies =
            TrustedProxies::parse(&["172.18.0.0/16".into(), "10.0.0.1".into(), "fd00::/8".into()]).unwrap();
        // The client wrote 1.1.1.1 itself; the first proxy appended the address it saw.
        let chain = headers(&[
            ("x-forwarded-for", "1.1.1.1, 198.51.100.7"),
            ("x-forwarded-for", "10.0.0.1"),
            ("x-forwarded-proto", "https"),
        ]);
        assert_eq!(
            proxies.client(ip("172.18.0.9"), &chain),
            (ip("198.51.100.7"), true)
        );
        let plain = headers(&[("x-forwarded-for", "198.51.100.7")]);
        assert_eq!(
            proxies.client(ip("::ffff:172.18.0.9"), &plain),
            (ip("198.51.100.7"), false)
        );
        assert_eq!(
            proxies.client(ip("fd00::2"), &headers(&[("x-forwarded-for", "2001:db8::1")])),
            (ip("2001:db8::1"), false)
        );
        // Nothing usable in the header: the proxy itself.
        let junk = headers(&[("x-forwarded-for", "not-an-address")]);
        assert_eq!(proxies.client(ip("172.18.0.9"), &junk), (ip("172.18.0.9"), false));
    }

    #[test]
    fn a_range_that_is_not_one_is_refused() {
        for bad in ["nope", "10.0.0.0/33", "10.0.0.0/x", "::1/129"] {
            assert!(TrustedProxies::parse(&[bad.into()]).is_err(), "{bad}");
        }
    }
}
