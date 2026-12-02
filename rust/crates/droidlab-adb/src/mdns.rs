//! Parsing `adb mdns services`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceKind {
    /// `_adb-tls-pairing._tcp`: the phone is showing a pairing dialog or scanned our QR.
    Pairing,
    /// `_adb-tls-connect._tcp`: a paired, wireless-debugging-enabled phone.
    Connect,
    /// `_adb._tcp`: legacy `adb tcpip` mode.
    Legacy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdnsService {
    pub name: String,
    pub kind: ServiceKind,
    /// `host:port`.
    pub endpoint: String,
}

pub fn parse_services(out: &str) -> Vec<MdnsService> {
    out.lines()
        .filter_map(|line| {
            let mut it = line.split_whitespace();
            let name = it.next()?;
            let ty = it.next()?;
            let endpoint = it.next()?;
            let kind = if ty.starts_with("_adb-tls-pairing.") {
                ServiceKind::Pairing
            } else if ty.starts_with("_adb-tls-connect.") {
                ServiceKind::Connect
            } else if ty.starts_with("_adb._tcp") {
                ServiceKind::Legacy
            } else {
                return None;
            };
            if !endpoint.contains(':') {
                return None;
            }
            Some(MdnsService {
                name: name.to_string(),
                kind,
                endpoint: endpoint.to_string(),
            })
        })
        .collect()
}
