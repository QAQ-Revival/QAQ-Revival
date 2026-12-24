//! When a site wants the user himself: errors that say so, and when his visit is over.
//!
//! Only the visible state of a page is read. A challenge is never answered or altered.

use std::fmt;

use super::browser::PageState;
use crate::prelude::*;

/// An error of a site. It can be shared between everyone who waited for the same request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteError {
    pub message: String,
    /// Set when the user has to sign in or pass a verification at this address first.
    pub verify_url: Option<String>,
}

impl fmt::Display for SiteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SiteError {}

impl From<&Error> for SiteError {
    fn from(error: &Error) -> Self {
        error.downcast_ref::<Self>().cloned().unwrap_or_else(|| Self { message: error.to_string(), verify_url: None })
    }
}

/// The error of a request the site answers only after the user visited `url`.
pub fn verify_required(message: impl Into<String>, url: impl Into<String>) -> Error {
    SiteError { message: message.into(), verify_url: Some(url.into()) }.into()
}

/// Where the user has to go before the request can succeed, if that is what went wrong.
pub fn verify_url(error: &Error) -> Option<&str> {
    error.downcast_ref::<SiteError>()?.verify_url.as_deref()
}

/// True once the page itself is there and no challenge stands before it.
pub fn can_finish(page: &PageState) -> bool {
    page.ready && !page.challenge && (200..400).contains(&page.status)
}

/// True for the same address apart from the fragment.
pub fn same_document(left: &str, right: &str) -> bool {
    let document = |value: &str| {
        let mut url = url::Url::parse(value).ok()?;
        url.set_fragment(None);
        Some(url)
    };
    matches!((document(left), document(right)), (Some(left), Some(right)) if left == right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visit_ends_only_on_the_page_itself() {
        let page = |ready, challenge, status| PageState { ready, challenge, status, ..Default::default() };
        assert!(!can_finish(&page(true, true, 200)));
        assert!(!can_finish(&page(false, false, 200)));
        assert!(!can_finish(&page(true, false, 403)));
        assert!(can_finish(&page(true, false, 200)));
        let topic = "https://www.loverslab.com/topic/231084-req-wuthering-waves";
        assert!(same_document(&format!("{topic}#comment-1"), topic));
        assert!(!same_document(topic, "https://www.loverslab.com/login/"));
    }

    #[test]
    fn the_address_to_visit_travels_with_the_error() {
        let error = verify_required("Verify", "https://gamebanana.com/mods/42");
        assert_eq!(verify_url(&error), Some("https://gamebanana.com/mods/42"));
        assert_eq!(SiteError::from(&error).message, "Verify");
        assert_eq!(verify_url(&anyhow::anyhow!("other")), None);
    }
}
