//! Адреса этого компьютера, которые можно сообщить друзьям: LAN и VPN
//! (Tailscale, ZeroTier, Radmin VPN, Hamachi, WireGuard…).

pub struct LocalAddr {
    pub label: &'static str,
    pub ip: String,
}

fn classify(name: &str, ip: std::net::Ipv4Addr) -> &'static str {
    let n = name.to_lowercase();
    let o = ip.octets();
    if n.contains("tailscale") || (o[0] == 100 && (64..128).contains(&o[1])) {
        "Tailscale"
    } else if n.starts_with("zt") || n.contains("zerotier") {
        "ZeroTier"
    } else if n.contains("radmin") || o[0] == 26 {
        "Radmin VPN"
    } else if n.contains("hamachi") || n.starts_with("ham") || o[0] == 25 {
        "Hamachi"
    } else if n.starts_with("wg") || n.starts_with("tun") || n.starts_with("tap") || n.starts_with("ppp") || n.contains("vpn") {
        "VPN"
    } else if n.starts_with("docker") || n.starts_with("br-") || n.starts_with("veth") || n.starts_with("virbr") || n.contains("vethernet") {
        ""
    } else {
        "Локальная сеть"
    }
}

pub fn local_addrs() -> Vec<LocalAddr> {
    let mut out: Vec<LocalAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| match i.ip() {
            std::net::IpAddr::V4(v4) if !v4.is_link_local() => {
                let label = classify(&i.name, v4);
                (!label.is_empty()).then(|| LocalAddr { label, ip: v4.to_string() })
            }
            _ => None,
        })
        .collect();
    // VPN — первыми: через них обычно играют по интернету
    out.sort_by_key(|a| (a.label == "Локальная сеть", a.ip.clone()));
    out
}
