use super::*;
use std::{fmt, process::Stdio};

const CURL: &str = r"C:\Windows\System32\curl.exe";
const RAW_ACCEPT: &str = "Accept: application/vnd.github.raw+json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Certificate,
    Proxy,
    Network,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failure {
    pub(crate) kind: Kind,
    host: &'static str,
    exit: Option<i32>,
    http: Option<u16>,
    schannel: Option<u32>,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "host={}", self.host)?;
        if let Some(code) = self.exit {
            write!(f, " curl={code}")?;
        }
        if let Some(code) = self.http {
            write!(f, " http={code}")?;
        }
        if let Some(code) = self.schannel {
            write!(f, " schannel=0x{code:08x}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Failure {}

fn build_args(
    url: &str,
    cap: u64,
    redirects: bool,
    seconds: u32,
    raw_contents: bool,
) -> Vec<String> {
    let mut args = vec![
        "-q".into(),
        "-sS".into(),
        "--proto".into(),
        "=https".into(),
        "--proto-redir".into(),
        "=https".into(),
        "--max-time".into(),
        seconds.to_string(),
        "--max-filesize".into(),
        cap.to_string(),
        "--header".into(),
        "Cache-Control: no-cache".into(),
    ];
    if raw_contents {
        args.push("--header".into());
        args.push(RAW_ACCEPT.into());
    }
    args.extend([
        "-A".into(),
        "TB371FC-Flash".into(),
        "--write-out".into(),
        "%{http_code}".into(),
        "--url".into(),
        url.into(),
    ]);
    if redirects {
        args.extend(["--location".into(), "--max-redirs".into(), "4".into()]);
    }
    args
}

pub(crate) fn request(
    url: &str,
    cap: u64,
    redirects: bool,
    seconds: u32,
    raw_contents: bool,
) -> Result<Option<Vec<u8>>> {
    let mut c = cmd(CURL);
    c.stdin(Stdio::null())
        .args(build_args(url, cap, redirects, seconds, raw_contents));
    let o = match c.output() {
        Ok(o) => o,
        Err(_) => {
            return Err(Box::new(Failure {
                kind: Kind::Other,
                host: allowed_host(url),
                exit: None,
                http: None,
                schannel: None,
            }));
        }
    };
    interpret_output(
        url,
        cap,
        o.status.code(),
        o.status.success(),
        o.stdout,
        &o.stderr,
    )
}

fn interpret_output(
    url: &str,
    cap: u64,
    exit: Option<i32>,
    success: bool,
    mut stdout: Vec<u8>,
    stderr: &[u8],
) -> Result<Option<Vec<u8>>> {
    let body_http = trailing_http_code(&stdout);
    if success && stdout.len() >= 3 && (stdout.len() - 3) as u64 <= cap {
        let end = stdout.len() - 3;
        match &stdout[end..] {
            b"200" => {
                stdout.truncate(end);
                return Ok(Some(stdout));
            }
            b"404" => return Ok(None),
            _ => {}
        }
    }
    let stderr_text = String::from_utf8_lossy(stderr);
    Err(Box::new(classify(url, exit, body_http, &stderr_text)))
}

fn allowed_host(url: &str) -> &'static str {
    let authority = url
        .strip_prefix("https://")
        .unwrap_or_default()
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    let host = authority.strip_suffix(":443").unwrap_or(authority);
    ["raw.githubusercontent.com", "api.github.com", "github.com"]
        .into_iter()
        .find(|known| host.eq_ignore_ascii_case(known))
        .unwrap_or("unknown")
}

fn parse_http_3(bytes: &[u8]) -> Option<u16> {
    if bytes.len() != 3 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let code = std::str::from_utf8(bytes).ok()?.parse::<u16>().ok()?;
    (100..=599).contains(&code).then_some(code)
}

fn trailing_http_code(stdout: &[u8]) -> Option<u16> {
    if stdout.len() < 3 {
        return None;
    }
    parse_http_3(&stdout[stdout.len() - 3..])
}

fn proxy_http_code(lower: &str) -> Option<u16> {
    for needle in ["connect tunnel failed, response ", "received http code "] {
        let mut rest = lower;
        while let Some(pos) = rest.find(needle) {
            let after = &rest[pos + needle.len()..];
            if let Some(code) = after.as_bytes().get(..3).and_then(parse_http_3) {
                let tail = &after[3..];
                let boundary_ok = tail.is_empty() || !tail.as_bytes()[0].is_ascii_alphanumeric();
                let proxy_match =
                    needle.starts_with("connect tunnel") || tail.starts_with(" from proxy");
                if boundary_ok && proxy_match {
                    return Some(code);
                }
            }
            rest = after;
        }
    }
    None
}

// Only use parenthesized Windows status codes from Schannel diagnostics.
fn schannel_code(lower: &str) -> Option<u32> {
    if !lower.contains("schannel:") {
        return None;
    }
    lower.split("(0x").skip(1).find_map(|part| {
        let (hex, _) = part.split_once(')')?;
        if hex.len() != 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let code = u32::from_str_radix(hex, 16).ok()?;
        matches!(
            code,
            0x8009_0000..=0x8009_ffff | 0x800b_0000..=0x800b_ffff | 0x8007_0000..=0x8007_ffff
        )
        .then_some(code)
    })
}

fn is_certificate_schannel(code: u32) -> bool {
    matches!(
        code,
        0x8009_2010 // CRYPT_E_REVOKED
            | 0x8009_2012 // CRYPT_E_NO_REVOCATION_CHECK
            | 0x8009_2013 // CRYPT_E_REVOCATION_OFFLINE
            | 0x8009_0322 // SEC_E_WRONG_PRINCIPAL
            | 0x8009_0325 // SEC_E_UNTRUSTED_ROOT
            | 0x8009_0327 // SEC_E_CERT_UNKNOWN
            | 0x8009_0328 // SEC_E_CERT_EXPIRED
            | 0x800B_0100..=0x800B_0114 // TRUST_E_* / CERT_E_*
    )
}

fn has_proxy_evidence(lower: &str) -> bool {
    [
        "connect tunnel failed",
        "proxy connect aborted",
        "from proxy",
        "could not resolve proxy",
        "couldn't resolve proxy",
        "failed to connect to proxy",
        "could not connect to proxy",
        "proxy authentication",
        "proxy handshake",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn has_certificate_evidence(lower: &str) -> bool {
    [
        "crypt_e_no_revocation_check",
        "crypt_e_revocation_offline",
        "crypt_e_revoked",
        "sec_e_untrusted_root",
        "sec_e_cert_expired",
        "sec_e_wrong_principal",
        "sec_e_cert_unknown",
        "cert_e_",
        "cert_trust_",
        "certgetcertificatechain",
        "revocation function was unable to check revocation",
        "certificate verify failed",
        "unable to get local issuer certificate",
        "self-signed certificate",
        "self signed certificate",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn classify(url: &str, exit: Option<i32>, body_http: Option<u16>, stderr: &str) -> Failure {
    let lower = stderr.to_ascii_lowercase();
    let http = body_http.or_else(|| proxy_http_code(&lower));
    let schannel = schannel_code(&lower);
    let kind = if http == Some(407) || matches!(exit, Some(5 | 97)) || has_proxy_evidence(&lower) {
        Kind::Proxy
    } else if matches!(exit, Some(51 | 58 | 60 | 77 | 83 | 90 | 91)) {
        Kind::Certificate
    } else if exit == Some(35) {
        if schannel.is_some_and(is_certificate_schannel) || has_certificate_evidence(&lower) {
            Kind::Certificate
        } else {
            Kind::Network
        }
    } else if matches!(exit, Some(6 | 7 | 18 | 28 | 52 | 55 | 56 | 92 | 95)) {
        Kind::Network
    } else {
        Kind::Other
    };
    Failure {
        kind,
        host: allowed_host(url),
        exit,
        http,
        schannel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_keep_restrictions_and_toggle_raw_accept_and_redirects() {
        let base = build_args(
            "https://api.github.com/repos/a/b/releases",
            1024,
            false,
            12,
            false,
        );
        assert_eq!(base.first().map(String::as_str), Some("-q"));
        assert!(base.windows(2).any(|w| w == ["--proto", "=https"]));
        assert!(base.windows(2).any(|w| w == ["--proto-redir", "=https"]));
        assert!(base.windows(2).any(|w| w == ["--max-time", "12"]));
        assert!(base.windows(2).any(|w| w == ["--max-filesize", "1024"]));
        assert!(base
            .windows(2)
            .any(|w| w == ["--header", "Cache-Control: no-cache"]));
        assert!(base.windows(2).any(|w| w == ["-A", "TB371FC-Flash"]));
        assert!(base
            .windows(2)
            .any(|w| w == ["--write-out", "%{http_code}"]));
        assert!(!base.iter().any(|a| a == RAW_ACCEPT));
        assert!(!base
            .iter()
            .any(|a| a == "--location" || a == "--max-redirs"));

        let raw = build_args(
            "https://api.github.com/repos/a/b/contents/f",
            512,
            true,
            10,
            true,
        );
        assert!(raw.windows(2).any(|w| w == ["--header", RAW_ACCEPT]));
        assert!(raw.iter().any(|a| a == "--location"));
        assert!(raw.windows(2).any(|w| w == ["--max-redirs", "4"]));

        for flag in [
            "-k",
            "--insecure",
            "--ssl-no-revoke",
            "--ssl-revoke-best-effort",
            "--proxy-insecure",
        ] {
            assert!(!base.iter().any(|a| a == flag));
            assert!(!raw.iter().any(|a| a == flag));
        }
    }

    #[test]
    fn output_handles_200_404_cap_and_downcast_failure() {
        let ok = interpret_output(
            "https://raw.githubusercontent.com/org/repo/main/catalog.json",
            4,
            Some(0),
            true,
            b"body200".to_vec(),
            b"",
        )
        .unwrap();
        assert_eq!(ok, Some(b"body".to_vec()));

        let missing = interpret_output(
            "https://raw.githubusercontent.com/org/repo/main/catalog.json",
            4,
            Some(0),
            true,
            b"not found404".to_vec(),
            b"",
        );
        assert!(missing.is_err());

        let missing_within_cap = interpret_output(
            "https://raw.githubusercontent.com/org/repo/main/catalog.json",
            16,
            Some(0),
            true,
            b"not found404".to_vec(),
            b"",
        )
        .unwrap();
        assert_eq!(missing_within_cap, None);

        let err = interpret_output(
            "https://api.github.com/repos/org/repo/releases",
            1024,
            Some(0),
            true,
            b"oops503".to_vec(),
            b"",
        )
        .unwrap_err();
        let failure = err.downcast_ref::<Failure>().expect("downcast Failure");
        assert_eq!(failure.kind, Kind::Other);
        assert_eq!(failure.to_string(), "host=api.github.com curl=0 http=503");
    }

    #[test]
    fn classifies_certificate_proxy_network_and_does_not_assume_cert_on_35() {
        let revocation = classify(
            "https://raw.githubusercontent.com/org/repo/main/file",
            Some(35),
            None,
            "curl: (35) schannel: next InitializeSecurityContext failed: CRYPT_E_NO_REVOCATION_CHECK (0x80092012) - The revocation function was unable to check revocation for the certificate.",
        );
        assert_eq!(revocation.kind, Kind::Certificate);
        assert_eq!(
            revocation.to_string(),
            "host=raw.githubusercontent.com curl=35 schannel=0x80092012"
        );

        let untrusted = classify(
            "https://github.com/org/repo/releases/download/v1/file",
            Some(60),
            None,
            "curl: (60) SSL certificate problem: unable to get local issuer certificate",
        );
        assert_eq!(untrusted.kind, Kind::Certificate);
        assert_eq!(untrusted.to_string(), "host=github.com curl=60");

        for stderr in [
            "",
            "curl: (35) schannel: failed to receive handshake, SSL/TLS connection failed",
            "curl: (35) schannel: next InitializeSecurityContext failed: SEC_E_ILLEGAL_MESSAGE (0x80090326)",
        ] {
            let tls_only = classify("https://api.github.com/repos/a/b", Some(35), None, stderr);
            assert_eq!(tls_only.kind, Kind::Network, "stderr={stderr}");
        }

        let proxy_407 = classify(
            "https://api.github.com/repos/a/b",
            Some(56),
            None,
            "curl: (56) CONNECT tunnel failed, response 407",
        );
        assert_eq!(proxy_407.kind, Kind::Proxy);
        assert_eq!(
            proxy_407.to_string(),
            "host=api.github.com curl=56 http=407"
        );

        let proxy_connect_legacy = classify(
            "https://api.github.com/repos/a/b",
            Some(56),
            None,
            "curl: (56) Received HTTP code 407 from proxy after CONNECT",
        );
        assert_eq!(proxy_connect_legacy.kind, Kind::Proxy);
        assert_eq!(proxy_connect_legacy.http, Some(407));

        let proxy_tunnel_502 = classify(
            "https://github.com/a/b",
            Some(56),
            None,
            "curl: (56) CONNECT tunnel failed, response 502",
        );
        assert_eq!(proxy_tunnel_502.kind, Kind::Proxy);
        assert_eq!(
            proxy_tunnel_502.to_string(),
            "host=github.com curl=56 http=502"
        );

        let proxy_dns = classify(
            "https://api.github.com/repos/a/b",
            Some(5),
            None,
            "curl: (5) Could not resolve proxy: secret-proxy.corp.local",
        );
        assert_eq!(proxy_dns.kind, Kind::Proxy);
        assert_eq!(proxy_dns.to_string(), "host=api.github.com curl=5");

        let http_407 = classify("https://github.com/a/b", Some(0), Some(407), "");
        assert_eq!(http_407.kind, Kind::Proxy);

        let timeout = classify(
            "https://api.github.com/repos/a/b",
            Some(28),
            None,
            "timed out",
        );
        assert_eq!(timeout.kind, Kind::Network);
    }

    #[test]
    fn display_and_debug_never_leak_secrets_urls_proxies_or_raw_stderr() {
        let failure = classify(
            "https://alice:TopSecretPass99@evil.github.com/private/path?token=dummy_token_123",
            Some(35),
            None,
            "curl: (35) schannel: next InitializeSecurityContext failed: CRYPT_E_NO_REVOCATION_CHECK (0X80092012) via http://bob:ProxyPass42@corp-proxy.internal:8080 Authorization: Bearer dummy_bearer_999 C:\\Users\\Alice\\file 0xdeadbeef",
        );
        assert_eq!(failure.kind, Kind::Certificate);
        let displayed = failure.to_string();
        let debugged = format!("{failure:?}");
        assert_eq!(displayed, "host=unknown curl=35 schannel=0x80092012");
        for secret in [
            "alice",
            "TopSecretPass99",
            "evil.github.com",
            "private/path",
            "dummy_token_123",
            "bob",
            "ProxyPass42",
            "corp-proxy.internal",
            "8080",
            "Bearer",
            "dummy_bearer_999",
            "Users",
            "deadbeef",
            "InitializeSecurityContext",
            "CRYPT_E_NO_REVOCATION_CHECK",
        ] {
            assert!(
                !displayed.contains(secret),
                "leaked {secret} in {displayed}"
            );
            assert!(!debugged.contains(secret), "leaked {secret} in {debugged}");
        }

        assert_eq!(
            allowed_host("https://API.GITHUB.COM:443/repos/a/b?k=secret"),
            "api.github.com"
        );
        assert_eq!(schannel_code("proxy.invalid 0x80092012"), None);
        assert_eq!(schannel_code("schannel: (0x80092012f)"), None);
        assert_eq!(
            allowed_host("https://user:pass@api.github.com/a"),
            "unknown"
        );
        assert_eq!(allowed_host("http://api.github.com/repos/a/b"), "unknown");
        assert_eq!(allowed_host("https://github.com.evil.test/x"), "unknown");
    }
}
