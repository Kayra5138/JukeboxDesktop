//! What lets a phone on the home network in, when a firewall keeps it out (the PC's
//! ufw dropped the phone's connection, and anyone may have the same). On Linux the commands for
//! the two firewalls that are commonly there, ufw and firewalld, written out for this network and
//! port, to be copied; on Windows and macOS the system asks itself, and the page says where to
//! find its answer again (crates/app/src/sync.rs). Only the home network is let in, never every
//! network the computer joins: a laptop in a café would have the port open there too.

use std::net::Ipv4Addr;

/// The port mDNS answers on, for the phone to find the computer by itself (§2).
pub const MDNS: u16 = 5353;

/// One firewall's lines, to be run in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    pub tool: &'static str,
    pub commands: Vec<String>,
}

/// The private IPv4 networks this computer is on, as `a.b.c.d/n`: the home network a phone shares.
pub fn home_networks() -> Vec<String> {
    let mut found: Vec<String> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.addr {
            if_addrs::IfAddr::V4(v4) if v4.ip.is_private() => Some(network(v4.ip, v4.netmask)),
            _ => None,
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

/// The network [ip] is on under [mask], written with its prefix length.
pub fn network(ip: Ipv4Addr, mask: Ipv4Addr) -> String {
    let bits = u32::from(mask);
    format!("{}/{}", Ipv4Addr::from(u32::from(ip) & bits), bits.count_ones())
}

/// The lines for ufw and for firewalld that let [networks] in to [port] and to mDNS. With no
/// home network known, ufw's lines let the port in from anywhere, as the plain form people know.
pub fn linux(networks: &[String], port: u16) -> Vec<Opening> {
    let ufw = if networks.is_empty() {
        vec![format!("sudo ufw allow {port}/tcp"), format!("sudo ufw allow {MDNS}/udp")]
    } else {
        networks
            .iter()
            .flat_map(|net| {
                [
                    format!("sudo ufw allow from {net} to any port {port} proto tcp"),
                    format!("sudo ufw allow from {net} to any port {MDNS} proto udp"),
                ]
            })
            .collect()
    };
    // firewalld lets a port in on the zone the network is in, the home one by its own rules.
    let firewalld = vec![
        format!("sudo firewall-cmd --permanent --add-port={port}/tcp"),
        "sudo firewall-cmd --permanent --add-service=mdns".to_string(),
        "sudo firewall-cmd --reload".to_string(),
    ];
    vec![Opening { tool: "ufw", commands: ufw }, Opening { tool: "firewalld", commands: firewalld }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_is_its_address_under_its_mask() {
        assert_eq!(network(Ipv4Addr::new(192, 168, 0, 12), Ipv4Addr::new(255, 255, 255, 0)), "192.168.0.0/24");
        assert_eq!(network(Ipv4Addr::new(10, 3, 7, 200), Ipv4Addr::new(255, 255, 0, 0)), "10.3.0.0/16");
    }

    /// The lines to run, the home network only; the plain form without one.
    #[test]
    fn the_home_network_is_let_in_and_no_other() {
        let lines = linux(&["192.168.0.0/24".to_string()], 47123);
        assert_eq!(lines[0].tool, "ufw");
        assert_eq!(
            lines[0].commands,
            [
                "sudo ufw allow from 192.168.0.0/24 to any port 47123 proto tcp",
                "sudo ufw allow from 192.168.0.0/24 to any port 5353 proto udp"
            ]
        );
        assert_eq!(lines[1].commands[0], "sudo firewall-cmd --permanent --add-port=47123/tcp");
        assert_eq!(linux(&[], 47200)[0].commands, ["sudo ufw allow 47200/tcp", "sudo ufw allow 5353/udp"]);
    }
}
