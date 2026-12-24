//! Which server a login of the QAQM service may be sent to.

use url::Url;

const RETIRED_HOST: &str = "direct.qaqm.top";
const HTTPS_HOSTS: [&str; 3] = ["qaqm.top", "www.qaqm.top", RETIRED_HOST];

fn service_url(value: &str) -> Option<Url> {
    let raw = value.trim().trim_end_matches('/');
    if raw.is_empty() {
        return None;
    }
    let has_scheme = pattern!(r"(?i)^[a-z][a-z0-9+.-]*://").is_match(raw);
    let mut url = Url::parse(&if has_scheme { raw.to_owned() } else { format!("https://{raw}") }).ok()?;
    if url.host_str()? == RETIRED_HOST {
        return Url::parse("https://qaqm.top").ok();
    }
    url.set_query(None);
    url.set_fragment(None);
    let path = url.path().trim_end_matches('/').to_owned();
    url.set_path(&path);
    Some(url)
}

/// Whether a login may be sent to the address at all.
pub fn is_secure_auth_url(value: &str) -> bool {
    service_url(value).is_some_and(|url| url.scheme() == "https")
}

/// Whether a login of one address is meant for the other too.
pub fn same_auth_service(left: &str, right: &str) -> bool {
    let (Some(left), Some(right)) = (service_url(left), service_url(right)) else { return false };
    let is_ours = |url: &Url| url.scheme() == "https" && url.host_str().is_some_and(|host| HTTPS_HOSTS.contains(&host));
    left == right || (is_ours(&left) && is_ours(&right))
}

/// The token to send to `target`, when it belongs to the service there.
pub fn resolve_auth_token<'a>(token: &'a str, auth_server: &str, target: &str) -> Option<&'a str> {
    let token = token.trim();
    (!token.is_empty() && is_secure_auth_url(target) && same_auth_service(auth_server, target)).then_some(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_goes_only_to_its_own_service_over_https() {
        assert_eq!(resolve_auth_token("t", "https://qaqm.top", "https://www.qaqm.top/"), Some("t"));
        assert_eq!(resolve_auth_token("t", "direct.qaqm.top", "https://qaqm.top"), Some("t"));
        assert_eq!(resolve_auth_token("t", "https://qaqm.top", "http://qaqm.top"), None);
        assert_eq!(resolve_auth_token("t", "https://qaqm.top", "https://market.test"), None);
        assert_eq!(resolve_auth_token(" t ", "https://market.test/a/", "https://Market.test/a"), Some("t"));
        assert_eq!(resolve_auth_token("", "https://qaqm.top", "https://qaqm.top"), None);
    }
}
