//! Fixed numbers and rules of contract v1 (§1, §2, §4).

/// The ports, tried in this order (§1).
pub const PORTS: [u16; 3] = [38917, 41873, 46391];

/// The custom header every call but `OPTIONS` carries, lower case (§2).
pub const HEADER: &str = "x-offcut-helper";

/// The one value the custom header may have (§2).
pub const HEADER_VALUE: &str = "1";

/// Offcut's own addresses, compiled in (§2). A new address needs a release.
pub const ALLOWED_ORIGINS: &[&str] = &["https://offcut-one.vercel.app"];

/// Contract version (§4, §12).
pub const API: u32 = 1;
pub const API_MINOR: u32 = 0;

/// The helper's own caps, whatever a job asks (§4): 4 hours, 16 GiB a file.
pub const MAX_DURATION_MS: u64 = 4 * 60 * 60 * 1000;
pub const MAX_BYTES: u64 = 16 * 1024 * 1024 * 1024;

/// Size limits on a request (§2).
pub const MAX_HEAD: usize = 16 * 1024;
pub const MAX_BODY: usize = 16 * 1024;

/// Which `Origin` values the helper answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origins {
    /// Exact origins, such as Offcut's address.
    pub exact: Vec<String>,
    /// Also `http://localhost:<port>` and `http://127.0.0.1:<port>`: debug builds only.
    pub dev: bool,
}

impl Origins {
    /// What a release build answers.
    pub fn release() -> Self {
        Self {
            exact: ALLOWED_ORIGINS.iter().map(|s| (*s).to_string()).collect(),
            dev: false,
        }
    }

    /// What this build answers: a debug build adds the localhost origins.
    pub fn for_this_build() -> Self {
        Self {
            dev: cfg!(debug_assertions),
            ..Self::release()
        }
    }

    pub fn allows(&self, origin: &str) -> bool {
        self.exact.iter().any(|o| o == origin) || (self.dev && is_dev_origin(origin))
    }
}

/// `http://localhost:<port>` or `http://127.0.0.1:<port>`, nothing more.
fn is_dev_origin(origin: &str) -> bool {
    let rest = origin
        .strip_prefix("http://localhost:")
        .or_else(|| origin.strip_prefix("http://127.0.0.1:"));
    match rest {
        Some(port) => {
            (1..=5).contains(&port.len())
                && port.bytes().all(|b| b.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|p| p != 0)
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_allows_offcut_only() {
        let o = Origins::release();
        assert!(o.allows("https://offcut-one.vercel.app"));
        for bad in [
            "https://offcut-one.vercel.app/",
            "http://offcut-one.vercel.app",
            "https://offcut-one.vercel.app.evil.example",
            "https://evil.example",
            "http://localhost:5173",
            "null",
            "",
        ] {
            assert!(!o.allows(bad), "{bad}");
        }
    }

    #[test]
    fn dev_adds_localhost_with_a_port_only() {
        let o = Origins {
            exact: vec![],
            dev: true,
        };
        assert!(o.allows("http://localhost:5173"));
        assert!(o.allows("http://127.0.0.1:4176"));
        for bad in [
            "http://localhost",
            "http://localhost:",
            "http://localhost:0",
            "http://localhost:70000",
            "http://localhost:123456",
            "http://localhost:80/x",
            "http://localhost:80@evil.example",
            "https://localhost:5173",
            "http://127.0.0.2:5173",
        ] {
            assert!(!o.allows(bad), "{bad}");
        }
    }

    #[test]
    fn caps_match_the_contract() {
        assert_eq!(MAX_DURATION_MS, 14_400_000);
        assert_eq!(MAX_BYTES, 17_179_869_184);
    }
}
