use crate::http::client::scoped_host;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use std::borrow::Cow;

/// Characters kept as-is in a query value; everything else is percent-encoded.
///
/// Session IDs and file tokens are chosen by the peer, so a value containing
/// `&`, `#` or `?` would otherwise change the shape of the request built
/// around it.
const QUERY_VALUE_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub struct TargetUrl<'a> {
    pub version: ApiVersion,
    pub protocol: &'static str,
    pub host: String,
    pub port: u16,
    pub path: &'static str,

    /// Query parameters as key-value pairs. Values are percent-encoded.
    pub params: &'a [(&'static str, &'a str)],
}

pub enum ApiVersion {
    V2,
    V3,
}

impl<'a> TargetUrl<'a> {
    pub fn to_string(&self) -> String {
        let base = format!(
            "{}://{}:{}/api/localsend/{}{}",
            self.protocol,
            // A scoped IPv6 address (`fe80::1%3`) cannot be represented in a
            // URL and becomes a synthetic host name instead.
            match scoped_host::encode(&self.host) {
                Some(encoded) => Cow::Owned(encoded),
                None => match self.host.contains(':') {
                    true => Cow::Owned(format!("[{}]", self.host)), // IPv6 addresses need to be enclosed in brackets
                    false => Cow::Borrowed(&self.host),
                },
            },
            self.port,
            match self.version {
                ApiVersion::V2 => "v2",
                ApiVersion::V3 => "v3",
            },
            self.path
        );
        if self.params.is_empty() {
            base
        } else {
            let query = self
                .params
                .iter()
                .map(|(k, v)| format!("{}={}", k, utf8_percent_encode(v, QUERY_VALUE_ENCODE_SET)))
                .collect::<Vec<_>>()
                .join("&");
            format!("{}?{}", base, query)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ApiVersion, TargetUrl};

    #[test]
    fn test_build_url_ipv4() {
        let url = TargetUrl {
            version: ApiVersion::V2,
            protocol: "https",
            host: "192.168.1.1".to_string(),
            port: 53317,
            path: "/register",
            params: &[],
        }
        .to_string();
        assert_eq!(url, "https://192.168.1.1:53317/api/localsend/v2/register");
    }

    #[test]
    fn test_build_url_ipv6() {
        let url = TargetUrl {
            version: ApiVersion::V2,
            protocol: "https",
            host: "::1".to_string(),
            port: 53317,
            path: "/register",
            params: &[],
        }
        .to_string();
        assert_eq!(url, "https://[::1]:53317/api/localsend/v2/register");
    }

    #[test]
    fn test_build_url_scoped_ipv6() {
        let url = TargetUrl {
            version: ApiVersion::V2,
            protocol: "https",
            host: "fe80::1%3".to_string(),
            port: 53317,
            path: "/register",
            params: &[],
        }
        .to_string();
        assert_eq!(
            url,
            "https://fe80--1s3.scoped.localsend.internal:53317/api/localsend/v2/register"
        );
    }

    /// A peer chooses the session ID and the file token it hands back, so
    /// those values must not be able to add or cut parameters.
    #[test]
    fn test_query_values_are_encoded() {
        let url = TargetUrl {
            version: ApiVersion::V2,
            protocol: "https",
            host: "192.168.1.1".to_string(),
            port: 53317,
            path: "/upload",
            params: &[
                ("sessionId", "a&token=stolen#"),
                ("fileId", "f 1"),
                ("token", "t/o+k"),
            ],
        }
        .to_string();
        assert_eq!(
            url,
            "https://192.168.1.1:53317/api/localsend/v2/upload\
             ?sessionId=a%26token%3Dstolen%23&fileId=f%201&token=t%2Fo%2Bk"
        );
    }

    #[test]
    fn test_build_url_http() {
        let url = TargetUrl {
            version: ApiVersion::V2,
            protocol: "http",
            host: "192.168.1.1".to_string(),
            port: 53317,
            path: "/info",
            params: &[],
        }
        .to_string();
        assert_eq!(url, "http://192.168.1.1:53317/api/localsend/v2/info");
    }
}
