//! What the api's answers mean, in words the screens show (the NSH app's `explain`), and the
//! small helpers every service's api call shares.

use serde_json::Value;

use crate::core::CoreError;
use crate::http::Response;
use crate::net::CoreNet;

/// The plain-language meaning of an api answer that isn't a success.
#[must_use]
pub(crate) fn explain(status: u16, body: &[u8]) -> CoreError {
    let word = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_default();
    let said = match (status, word.as_str()) {
        (403, "invite") => {
            "This code doesn't work. It may have been used already or expired. Ask your friend for a new one."
        }
        (403, "challenge") => "The sign-up check expired. Try again.",
        (409, "taken") => "That username is taken. Try another one.",
        (400, "proof") => "That username can't be used.",
        (401, _) => "The server didn't recognise this device.",
        (403, "pending") => "This device is still waiting to be approved by your phone.",
        (403, "primary") => "Only your main phone can do that.",
        (423, _) => "Too many wrong PINs. Wait a while, or set a new PIN on your main phone.",
        (429, "plan") => {
            "You've added all the sticker packs your plan allows this month. Plus allows more."
        }
        (429, _) => "Too many tries. Wait a moment and try again.",
        (409, "limit") => {
            "You've reached your plan's device limit. Plus allows more, and no device is removed."
        }
        (413, "plan") => "This file is larger than your plan allows. Plus raises the limit.",
        (403, "suspended") => {
            "Your account is suspended, so it can't do this. You can still read, export and appeal."
        }
        (403, "standing") => "Your account is limited for a while, so it can't do this yet.",
        (503, _) => "The server isn't offering this yet.",
        _ => {
            return CoreError::Refused(format!(
                "The server answered {status}{}.",
                if word.is_empty() {
                    String::new()
                } else {
                    format!(" ({word})")
                }
            ));
        }
    };
    CoreError::Refused(said.to_owned())
}

/// The answer's JSON when it is a success, else what it means.
pub(crate) fn ok_json(r: &Response) -> Result<Value, CoreError> {
    if !(200..300).contains(&r.status) {
        return Err(explain(r.status, &r.body));
    }
    if r.body.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&r.body).map_err(|_| incomplete())
}

/// The server answered without what it should have.
#[must_use]
pub(crate) fn incomplete() -> CoreError {
    CoreError::Refused("The server's answer was incomplete.".into())
}

/// A signed call; a network failure reads as one.
pub(crate) async fn call(
    net: &CoreNet,
    method: &str,
    path: &str,
    body: Option<Vec<u8>>,
) -> Result<Response, CoreError> {
    net.signed(method, path, body)
        .await
        .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))
}

/// A signed call whose answer must be a success with JSON.
pub(crate) async fn json(
    net: &CoreNet,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Result<Value, CoreError> {
    let body = body.map(|b| b.to_string().into_bytes());
    ok_json(&call(net, method, path, body).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_read_as_the_nsh_app_said_them() {
        assert_eq!(
            explain(409, br#"{"error":"taken"}"#),
            CoreError::Refused("That username is taken. Try another one.".into())
        );
        assert_eq!(
            explain(418, b""),
            CoreError::Refused("The server answered 418.".into())
        );
        assert_eq!(
            explain(500, br#"{"error":"db"}"#),
            CoreError::Refused("The server answered 500 (db).".into())
        );
    }
}
