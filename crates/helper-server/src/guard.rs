//! The checks every call passes before anything else (contract §2), and
//! the headers every answer carries.

use helper_core::Origins;
use helper_core::contract::{HEADER, HEADER_VALUE};

use crate::http::{Request, Response, Single};

/// Why a request was refused. Kept for the log: no link, no title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Host,
    Origin,
    Header,
}

/// What the checks allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pass {
    /// A preflight from an allowed origin.
    Preflight { origin: String },
    /// A call from an allowed origin with the custom header.
    Call { origin: String },
}

/// The §2 checks, in the contract's order: `Host`, `Origin`, the header.
pub fn check(req: &Request, port: u16, origins: &Origins) -> Result<Pass, Refusal> {
    let host = format!("127.0.0.1:{port}");
    if req.single("host") != Single::One(&host) {
        return Err(Refusal::Host);
    }
    let origin = match req.single("origin") {
        Single::One(o) if origins.allows(o) => o.to_string(),
        _ => return Err(Refusal::Origin),
    };
    if req.method == "OPTIONS" {
        return Ok(Pass::Preflight { origin });
    }
    if req.single(HEADER) != Single::One(HEADER_VALUE) {
        return Err(Refusal::Header);
    }
    Ok(Pass::Call { origin })
}

/// The answer to a refusal: `403`, empty. Only the header check, whose
/// origin is known to be allowed, carries CORS, so the page can read it.
pub fn refused(why: Refusal, req: &Request) -> Response {
    let r = Response::empty(403).header("Cache-Control", "no-store");
    match (why, req.single("origin")) {
        (Refusal::Header, Single::One(o)) => with_cors(r, o),
        _ => r,
    }
}

/// The headers every answer to an allowed origin carries (§2).
pub fn with_cors(r: Response, origin: &str) -> Response {
    r.header("Access-Control-Allow-Origin", origin)
        .header("Vary", "Origin")
        .header(
            "Access-Control-Expose-Headers",
            "Content-Length, Content-Range, Content-Type",
        )
        .header("Cross-Origin-Resource-Policy", "cross-origin")
        .header("Cache-Control", "no-store")
}

/// The answer to an allowed preflight (§2).
pub fn preflight(origin: &str) -> Response {
    with_cors(Response::empty(204), origin)
        .header("Access-Control-Allow-Methods", "GET, POST, DELETE, OPTIONS")
        .header(
            "Access-Control-Allow-Headers",
            "x-offcut-helper, content-type",
        )
        .header("Access-Control-Max-Age", "600")
}

#[cfg(test)]
mod tests {
    use super::*;

    const O: &str = "https://offcut-one.vercel.app";

    fn req(method: &str, headers: &[(&str, &str)]) -> Request {
        Request {
            method: method.into(),
            path: "/v1/hello".into(),
            query: String::new(),
            headers: headers
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
            body: Vec::new(),
        }
    }

    fn run(method: &str, headers: &[(&str, &str)]) -> Result<Pass, Refusal> {
        check(&req(method, headers), 38917, &Origins::release())
    }

    #[test]
    fn a_right_call_passes() {
        let r = run(
            "GET",
            &[
                ("host", "127.0.0.1:38917"),
                ("origin", O),
                ("x-offcut-helper", "1"),
            ],
        );
        assert_eq!(r, Ok(Pass::Call { origin: O.into() }));
    }

    #[test]
    fn a_preflight_needs_no_custom_header() {
        let r = run("OPTIONS", &[("host", "127.0.0.1:38917"), ("origin", O)]);
        assert_eq!(r, Ok(Pass::Preflight { origin: O.into() }));
    }

    #[test]
    fn host_is_checked_first_and_exactly() {
        for host in [
            "localhost:38917",
            "127.0.0.1:41873",
            "127.0.0.1",
            "evil.example",
            "127.0.0.1:38917 ",
        ] {
            let r = run(
                "GET",
                &[("host", host), ("origin", O), ("x-offcut-helper", "1")],
            );
            assert_eq!(r, Err(Refusal::Host), "{host}");
        }
        let none = run("GET", &[("origin", O), ("x-offcut-helper", "1")]);
        assert_eq!(none, Err(Refusal::Host));
        let twice = run(
            "GET",
            &[
                ("host", "127.0.0.1:38917"),
                ("host", "127.0.0.1:38917"),
                ("origin", O),
            ],
        );
        assert_eq!(twice, Err(Refusal::Host));
        // A wrong host with a wrong origin is still refused for the host.
        let both = run(
            "GET",
            &[("host", "evil"), ("origin", "https://evil.example")],
        );
        assert_eq!(both, Err(Refusal::Host));
    }

    #[test]
    fn origin_is_required_and_matched() {
        let h = ("host", "127.0.0.1:38917");
        let x = ("x-offcut-helper", "1");
        assert_eq!(run("GET", &[h, x]), Err(Refusal::Origin));
        assert_eq!(
            run("GET", &[h, ("origin", "https://evil.example"), x]),
            Err(Refusal::Origin)
        );
        assert_eq!(
            run("GET", &[h, ("origin", "null"), x]),
            Err(Refusal::Origin)
        );
        assert_eq!(
            run("GET", &[h, ("origin", O), ("origin", O), x]),
            Err(Refusal::Origin)
        );
        assert_eq!(
            run("OPTIONS", &[h, ("origin", "https://evil.example")]),
            Err(Refusal::Origin)
        );
    }

    #[test]
    fn the_custom_header_must_be_exactly_one() {
        let h = ("host", "127.0.0.1:38917");
        let o = ("origin", O);
        assert_eq!(run("GET", &[h, o]), Err(Refusal::Header));
        assert_eq!(
            run("POST", &[h, o, ("x-offcut-helper", "0")]),
            Err(Refusal::Header)
        );
        assert_eq!(
            run(
                "GET",
                &[h, o, ("x-offcut-helper", "1"), ("x-offcut-helper", "1")]
            ),
            Err(Refusal::Header)
        );
    }

    #[test]
    fn refusals_leak_no_cors_except_for_the_header() {
        let bad = req("GET", &[("origin", "https://evil.example")]);
        assert!(
            refused(Refusal::Origin, &bad).headers.is_empty()
                || !has_acao(&refused(Refusal::Origin, &bad))
        );
        let good = req("GET", &[("origin", O)]);
        assert!(has_acao(&refused(Refusal::Header, &good)));
        assert!(!has_acao(&refused(Refusal::Host, &good)));
    }

    fn has_acao(r: &Response) -> bool {
        r.headers
            .iter()
            .any(|(k, _)| k == "Access-Control-Allow-Origin")
    }
}
