//! Organization API address allowlists.
//!
//! A list is a comma- or whitespace-separated set of IPv4/IPv6 addresses and
//! CIDR blocks. An empty list allows every address; a non-empty list denies
//! requests whose client address is missing, unparseable, or outside it.

use std::net::IpAddr;

/// Parse the list into `(network, prefix)` pairs, skipping invalid entries.
pub fn parse(list: &str) -> Vec<(IpAddr, u8)> {
    list.split([',', ' ', '\n', '\t'])
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .filter_map(parse_entry)
        .collect()
}

fn parse_entry(entry: &str) -> Option<(IpAddr, u8)> {
    match entry.split_once('/') {
        Some((address, prefix)) => {
            let address: IpAddr = address.trim().parse().ok()?;
            let prefix: u8 = prefix.trim().parse().ok()?;
            let max = match address {
                IpAddr::V4(_) => 32,
                IpAddr::V6(_) => 128,
            };
            (prefix <= max).then_some((address, prefix))
        }
        None => {
            let address: IpAddr = entry.parse().ok()?;
            let max = match address {
                IpAddr::V4(_) => 32,
                IpAddr::V6(_) => 128,
            };
            Some((address, max))
        }
    }
}

/// The first entry that is not an address or a valid CIDR block.
pub fn invalid_entry(list: &str) -> Option<String> {
    list.split([',', ' ', '\n', '\t'])
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .find(|entry| parse_entry(entry).is_none())
        .map(ToString::to_string)
}

/// Whether `address` may use the organization's API. A missing or malformed
/// client address is denied when the list is non-empty.
pub fn allows(list: &str, address: &str) -> bool {
    let entries = parse(list);
    if entries.is_empty() {
        return true;
    }

    let Ok(address) = address.trim().parse::<IpAddr>() else {
        return false;
    };

    entries
        .iter()
        .any(|(network, prefix)| covers(*network, *prefix, address))
}

fn covers(network: IpAddr, prefix: u8, address: IpAddr) -> bool {
    match (network, address) {
        (IpAddr::V4(network), IpAddr::V4(address)) => {
            let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
            u32::from(network) & mask == u32::from(address) & mask
        }
        (IpAddr::V6(network), IpAddr::V6(address)) => {
            let mask = if prefix == 0 { 0 } else { u128::MAX << (128 - prefix) };
            u128::from(network) & mask == u128::from(address) & mask
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{allows, invalid_entry, parse};

    #[test]
    fn an_empty_list_allows_everyone() {
        assert!(allows("", "203.0.113.9"));
        assert!(allows("  ,  ", "203.0.113.9"));
    }

    #[test]
    fn matches_ipv4_cidrs_and_single_addresses() {
        let list = "203.0.113.0/24, 198.51.100.7";
        assert!(allows(list, "203.0.113.9"));
        assert!(!allows(list, "203.0.114.9"));
        assert!(allows(list, "198.51.100.7"));
        assert!(!allows(list, "198.51.100.8"));
    }

    #[test]
    fn matches_ipv6_cidrs_and_rejects_mixed_families() {
        let list = "2001:db8::/32";
        assert!(allows(list, "2001:db8::1"));
        assert!(!allows(list, "2001:db9::1"));
        assert!(!allows(list, "203.0.113.9"));
        assert!(!allows(list, "not-an-address"));
    }

    #[test]
    fn reports_invalid_entries_and_ignores_them_in_parse() {
        assert_eq!(invalid_entry("10.0.0.0/8, nope").as_deref(), Some("nope"));
        assert_eq!(invalid_entry("10.0.0.0/8, 10.0.0.1/33").as_deref(), Some("10.0.0.1/33"));
        assert_eq!(parse("10.0.0.0/8, nope").len(), 1);
    }

    #[test]
    fn a_zero_prefix_covers_the_whole_family() {
        assert!(allows("0.0.0.0/0", "203.0.113.9"));
        assert!(allows("::/0", "2001:db8::1"));
    }
}
