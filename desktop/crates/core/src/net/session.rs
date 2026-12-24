//! Who the user is to the QAQM server.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::qaqm;
use crate::{
    market::access,
    support::{
        config::{self, Fields},
        prefs,
    },
};

const SESSION: &str = "qaqm-auth-session";

/// The signed-in account. Its token goes only to the server that gave it, over HTTPS.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AuthSession {
    pub token: String,
    pub server_url: String,
    pub user_name: String,
}

impl AuthSession {
    /// Tells accounts apart without being shown: `anonymous`, or the server and the token.
    pub fn identity(session: Option<&Self>) -> String {
        match session {
            Some(session) => format!("{}|{}", session.server_url, session.token),
            None => "anonymous".into(),
        }
    }

    /// `{ token, serverUrl, user: { username } }`, as the pages of the Electron manager keep it.
    fn from_saved(saved: &Value) -> Option<Self> {
        let text = |value: &Value| value.as_str().map(str::trim).unwrap_or_default().to_owned();
        let server = text(&saved["serverUrl"]);
        let session = Self {
            token: text(&saved["token"]),
            server_url: if server.is_empty() { qaqm::DEFAULT_SERVER_URL.into() } else { server.trim_end_matches('/').into() },
            user_name: text(&saved["user"]["username"]),
        };
        (!session.token.is_empty() && access::is_secure_auth_url(&session.server_url)).then_some(session)
    }
}

/// The saved account, whatever server is in use.
pub fn auth_session() -> Option<AuthSession> {
    AuthSession::from_saved(&prefs::json(SESSION)?)
}

/// The saved account if it may be used with `server_url`.
pub fn auth_session_for(server_url: &str) -> Option<AuthSession> {
    let is_same = access::is_secure_auth_url(server_url);
    auth_session().filter(|session| is_same && access::same_auth_service(&session.server_url, server_url))
}

/// This installation's name for itself, `clientId` of the configuration.
pub fn client_id() -> String {
    let id = config::read(|config| config.text("clientId"));
    if id.is_empty() { prefs::get("clientId").unwrap_or_default() } else { id }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_saved_account_needs_a_token_and_a_secure_server() {
        let saved = json!({ "token": " t ", "serverUrl": "https://qaqm.top/", "user": { "username": "女主" } });
        let session = AuthSession::from_saved(&saved).unwrap();
        assert_eq!(session, AuthSession { token: "t".into(), server_url: "https://qaqm.top".into(), user_name: "女主".into() });
        assert_eq!(AuthSession::identity(Some(&session)), "https://qaqm.top|t");
        assert_eq!(AuthSession::from_saved(&json!({ "token": "t", "serverUrl": "http://qaqm.top" })), None);
        assert_eq!(AuthSession::from_saved(&json!({ "serverUrl": "https://qaqm.top" })), None);
        assert_eq!(AuthSession::from_saved(&Value::Null), None);
    }
}
