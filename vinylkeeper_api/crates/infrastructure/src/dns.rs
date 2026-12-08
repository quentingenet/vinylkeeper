//! The deliverability check of email_validator 2.3 (deliverability.py), with the resolvers of
//! /etc/resolv.conf as dnspython uses them.
//!
//! The domain must have an MX record other than the null MX of RFC 7505, or failing any MX, a
//! global A or AAAA address and no SPF record that refuses all mail. A missing domain or a broken
//! answer refuses the address. No answer in time, or no server able to answer, accepts it: an
//! outage of the DNS must not stop people from signing up.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use hickory_resolver::TokioResolver;
use hickory_resolver::net::{DnsError, NetError};
use hickory_resolver::proto::rr::{RData, RecordType};
use vinylkeeper_application::signup::MailDomains;
use vinylkeeper_domain::email::ValidEmail;

/// DEFAULT_TIMEOUT of email_validator: the time a whole lookup may take
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct DnsMailDomains {
    resolver: TokioResolver,
}

impl DnsMailDomains {
    pub fn from_system() -> Result<Self, NetError> {
        let resolver = TokioResolver::builder_tokio()?.build()?;
        Ok(Self { resolver })
    }
}

/// What one lookup gives, in the terms of dnspython
#[derive(Debug)]
enum Lookup {
    Records(Vec<RData>),
    /// The name exists without records of this type (NoAnswer)
    NoAnswer,
    /// The name does not exist (NXDOMAIN)
    NxDomain,
    /// No server could answer, or not in time (NoNameservers, Timeout): no verdict
    Unknown,
    /// Any other failure, which refuses the address
    Failed(String),
}

fn classify(error: &NetError) -> Lookup {
    match error {
        NetError::Dns(DnsError::NoRecordsFound(_)) if error.is_nx_domain() => Lookup::NxDomain,
        NetError::Dns(DnsError::NoRecordsFound(_)) => Lookup::NoAnswer,
        // SERVFAIL, REFUSED and the like from every server
        NetError::Dns(DnsError::ResponseCode(_)) => Lookup::Unknown,
        NetError::Timeout | NetError::NoConnections | NetError::Busy => Lookup::Unknown,
        error if error.is_transport_error() => Lookup::Unknown,
        error => Lookup::Failed(error.to_string()),
    }
}

/// Python's ipaddress is_global: not in the special registries of IANA, nor in 100.64.0.0/10
fn is_global(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => is_global_v4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_global_v4(v4),
            None => is_global_v6(v6),
        },
    }
}

fn in_v4(address: Ipv4Addr, network: [u8; 4], prefix: u32) -> bool {
    let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
    u32::from(address) & mask == u32::from(Ipv4Addr::from(network)) & mask
}

fn is_global_v4(address: Ipv4Addr) -> bool {
    const PRIVATE: [([u8; 4], u32); 14] = [
        ([0, 0, 0, 0], 8),
        ([10, 0, 0, 0], 8),
        ([127, 0, 0, 0], 8),
        ([169, 254, 0, 0], 16),
        ([172, 16, 0, 0], 12),
        ([192, 0, 0, 0], 24),
        ([192, 0, 0, 170], 31),
        ([192, 0, 2, 0], 24),
        ([192, 168, 0, 0], 16),
        ([198, 18, 0, 0], 15),
        ([198, 51, 100, 0], 24),
        ([203, 0, 113, 0], 24),
        ([240, 0, 0, 0], 4),
        ([255, 255, 255, 255], 32),
    ];
    const EXCEPTIONS: [[u8; 4]; 2] = [[192, 0, 0, 9], [192, 0, 0, 10]];
    let private = PRIVATE
        .iter()
        .any(|&(net, prefix)| in_v4(address, net, prefix))
        && !EXCEPTIONS.iter().any(|&net| in_v4(address, net, 32));
    !private && !in_v4(address, [100, 64, 0, 0], 10)
}

fn in_v6(address: Ipv6Addr, network: Ipv6Addr, prefix: u32) -> bool {
    let mask = u128::MAX.checked_shl(128 - prefix).unwrap_or(0);
    u128::from(address) & mask == u128::from(network) & mask
}

fn is_global_v6(address: Ipv6Addr) -> bool {
    const PRIVATE: [(u128, u32); 11] = [
        (0x0000_0000_0000_0000_0000_0000_0000_0001, 128),
        (0, 128),
        (0x0000_0000_0000_0000_0000_ffff_0000_0000, 96),
        (0x0064_ff9b_0001_0000_0000_0000_0000_0000, 48),
        (0x0100_0000_0000_0000_0000_0000_0000_0000, 64),
        (0x2001_0000_0000_0000_0000_0000_0000_0000, 23),
        (0x2001_0db8_0000_0000_0000_0000_0000_0000, 32),
        (0x2002_0000_0000_0000_0000_0000_0000_0000, 16),
        (0x3fff_0000_0000_0000_0000_0000_0000_0000, 20),
        (0xfc00_0000_0000_0000_0000_0000_0000_0000, 7),
        (0xfe80_0000_0000_0000_0000_0000_0000_0000, 10),
    ];
    const EXCEPTIONS: [(u128, u32); 6] = [
        (0x2001_0001_0000_0000_0000_0000_0000_0001, 128),
        (0x2001_0001_0000_0000_0000_0000_0000_0002, 128),
        (0x2001_0003_0000_0000_0000_0000_0000_0000, 32),
        (0x2001_0004_0112_0000_0000_0000_0000_0000, 48),
        (0x2001_0020_0000_0000_0000_0000_0000_0000, 28),
        (0x2001_0030_0000_0000_0000_0000_0000_0000, 28),
    ];
    let inside = |&(net, prefix): &(u128, u32)| in_v6(address, Ipv6Addr::from(net), prefix);
    !(PRIVATE.iter().any(inside) && !EXCEPTIONS.iter().any(inside))
}

impl DnsMailDomains {
    async fn lookup(&self, domain: &str, record_type: RecordType) -> Lookup {
        // The trailing dot keeps the search domains of resolv.conf out, as dnspython does
        let name = format!("{domain}.");
        let query = self.resolver.lookup(name.as_str(), record_type);
        match tokio::time::timeout(LOOKUP_TIMEOUT, query).await {
            Err(_) => Lookup::Unknown,
            Ok(Err(error)) => classify(&error),
            Ok(Ok(lookup)) => Lookup::Records(
                lookup
                    .answers()
                    .iter()
                    .filter(|record| record.record_type() == record_type)
                    .map(|record| record.data.clone())
                    .collect(),
            ),
        }
    }

    /// A or AAAA records with a global address
    async fn has_global_address(
        &self,
        domain: &str,
        record_type: RecordType,
    ) -> Result<bool, Verdict> {
        match self.lookup(domain, record_type).await {
            Lookup::Records(records) => Ok(records.iter().any(|data| match data {
                RData::A(a) => is_global(IpAddr::V4(a.0)),
                RData::AAAA(aaaa) => is_global(IpAddr::V6(aaaa.0)),
                _ => false,
            })),
            Lookup::NoAnswer => Ok(false),
            other => Err(Verdict::from(other)),
        }
    }

    async fn verdict(&self, email: &ValidEmail) -> Verdict {
        let domain = &email.ascii_domain;
        match self.lookup(domain, RecordType::MX).await {
            Lookup::Records(records) => {
                let accepts_mail = records.iter().any(|data| match data {
                    RData::MX(mx) => !mx.exchange.is_root(),
                    _ => false,
                });
                return if accepts_mail {
                    Verdict::Deliverable
                } else {
                    Verdict::Refused(format!(
                        "The domain name {} does not accept email.",
                        email.domain
                    ))
                };
            }
            Lookup::NoAnswer => {}
            other => return Verdict::from(other).named(&email.domain),
        }
        // No MX at all: the domain itself may receive mail on a global address
        for record_type in [RecordType::A, RecordType::AAAA] {
            match self.has_global_address(domain, record_type).await {
                Ok(true) => return self.spf_verdict(email).await,
                Ok(false) => {}
                Err(verdict) => return verdict.named(&email.domain),
            }
        }
        Verdict::Refused(format!(
            "The domain name {} does not accept email.",
            email.domain
        ))
    }

    /// `v=spf1 -all` says the domain sends no mail, so it receives none either
    async fn spf_verdict(&self, email: &ValidEmail) -> Verdict {
        match self.lookup(&email.ascii_domain, RecordType::TXT).await {
            Lookup::Records(records) => {
                let refuses_all = records.iter().any(|data| match data {
                    RData::TXT(txt) => txt.txt_data.concat() == b"v=spf1 -all",
                    _ => false,
                });
                if refuses_all {
                    Verdict::Refused(format!(
                        "The domain name {} does not send email.",
                        email.domain
                    ))
                } else {
                    Verdict::Deliverable
                }
            }
            Lookup::NoAnswer => Verdict::Deliverable,
            other => Verdict::from(other).named(&email.domain),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Deliverable,
    /// No answer to go by: accepted
    Unknown,
    Refused(String),
    /// The domain does not exist, its name is added by `named`
    NxDomain,
}

impl From<Lookup> for Verdict {
    fn from(lookup: Lookup) -> Self {
        match lookup {
            Lookup::NxDomain => Self::NxDomain,
            Lookup::Unknown => Self::Unknown,
            Lookup::Failed(error) => Self::Refused(format!(
                "There was an error while checking if the domain name in the email address is \
                 deliverable: {error}"
            )),
            Lookup::Records(_) | Lookup::NoAnswer => Self::Deliverable,
        }
    }
}

impl Verdict {
    fn named(self, domain: &str) -> Self {
        match self {
            Self::NxDomain => Self::Refused(format!("The domain name {domain} does not exist.")),
            other => other,
        }
    }
}

impl MailDomains for DnsMailDomains {
    async fn check(&self, email: &ValidEmail) -> Result<(), String> {
        match self.verdict(email).await {
            Verdict::Deliverable | Verdict::Unknown => Ok(()),
            Verdict::Refused(reason) => Err(reason),
            Verdict::NxDomain => Err(format!("The domain name {} does not exist.", email.domain)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn global(text: &str) -> bool {
        is_global(text.parse().unwrap())
    }

    /// Each one checked with ipaddress.ip_address(text).is_global on Python 3.12
    #[test]
    fn global_addresses_match_python() {
        for text in [
            "1.1.1.1",
            "8.8.8.8",
            "192.0.0.9",
            "2a00:1450:4007::1",
            "2001:20::1",
            "::ffff:8.8.8.8",
        ] {
            assert!(global(text), "{text}");
        }
        for text in [
            "10.1.2.3",
            "127.0.0.1",
            "100.64.0.1",
            "192.0.0.1",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.1.1",
            "255.255.255.255",
            "0.1.2.3",
            "::1",
            "fe80::1",
            "fd00::1",
            "2001:db8::1",
            "::ffff:10.0.0.1",
            "2002::1",
        ] {
            assert!(!global(text), "{text}");
        }
    }

    /// cargo test -p vinylkeeper-infrastructure dns_of_real_domains -- --ignored
    #[tokio::test]
    #[ignore = "needs the network"]
    async fn dns_of_real_domains() {
        let domains = DnsMailDomains::from_system().unwrap();
        let check = |email: &'static str| {
            let domains = domains.clone();
            async move {
                domains
                    .check(&vinylkeeper_domain::email::validate(email).unwrap())
                    .await
            }
        };
        assert_eq!(check("someone@gmail.com").await, Ok(()));
        assert_eq!(
            check("someone@example.com").await,
            Err("The domain name example.com does not accept email.".to_owned())
        );
        assert_eq!(
            check("someone@no-such-host.example.org").await,
            Err("The domain name no-such-host.example.org does not exist.".to_owned())
        );
    }
}
