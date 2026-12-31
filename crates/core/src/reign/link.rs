//! Decode copied operator links for local review only. Fragments are never
//! dialled, printed, used as account IDs, or taken from a discovery response.
use super::*;
use reign_client::ConnectionLink;

pub struct LinkPreview {
    pub address: String,
    pub fingerprint: String,
    pub offer: String,
}

impl LinkPreview {
    pub fn parse(value: &str, pin: &str, paired: bool) -> Result<Self> {
        let (address, fingerprint, offer) = match value.trim().parse::<ConnectionLink>()? {
            ConnectionLink::Direct(link) => {
                ensure!(!paired, "请在「服务器直连」中粘贴直连链接");
                (
                    link.address().to_owned(),
                    link.fingerprint().to_owned(),
                    String::new(),
                )
            }
            ConnectionLink::Device(link) => {
                ensure!(paired, "请在「设备配对」中粘贴设备专属链接");
                (
                    format!("route://id/{}", link.id()),
                    link.fingerprint().to_owned(),
                    link.pairing_file(),
                )
            }
        };
        ensure!(
            pin.trim().is_empty() || normalize_pin(pin)? == fingerprint,
            "链接与已输入的指纹不同，已停止连接"
        );
        Ok(Self {
            address,
            fingerprint,
            offer,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_is_local_and_never_replaces_a_supplied_pin() {
        let pin = "aA".repeat(32);
        let link = format!("route://[2001:db8::1]#sha256={pin}");
        let preview = LinkPreview::parse(&link, "", false).unwrap();
        assert_eq!(preview.address, "route://[2001:db8::1]:8788");
        assert_eq!(preview.fingerprint, pin.to_ascii_lowercase());
        assert!(preview.offer.is_empty());
        assert!(LinkPreview::parse(&link, "", true).is_err());
        assert!(LinkPreview::parse(&link, &"0".repeat(64), false).is_err());
        for wrong in [
            format!("http://localhost:8780#sha256={pin}"),
            format!("route://user@host#sha256={pin}"),
            format!("route://host?token=x#sha256={pin}"),
            format!("route://host#pin={pin}"),
            format!("route://host#sha256={pin}#sha256={pin}"),
            format!("route://host#sha256={pin}&password=test"),
            format!("route://host#reign-v1=data&sha256={pin}"),
        ] {
            assert!(LinkPreview::parse(&wrong, "", false).is_err());
        }
    }
}
