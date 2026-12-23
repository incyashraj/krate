//! Signing out ends the sign-in on the hub, not only on this phone
//! (K-1558).
//!
//! Removing account.json alone left the token working everywhere else: a
//! copy of it (a backup, another app that got the file) still signed in for
//! the rest of its life. So the hub is asked first to end the session this
//! token is, `DELETE /account/sessions/<id>` with the token itself as the
//! proof, and the file goes whatever the hub said. A GitHub sign-in ends
//! that one token at GitHub; the person's other sign-ins, and Krate's place
//! under their GitHub applications, stay.
//!
//! Account.java signs the Android home out the same way; the iPhone native
//! Player includes this file with account.rs (crates/player-ios).

use std::path::Path;
use std::time::Duration;

/// How long signing out waits for the hub before signing out here anyway.
pub const WAIT: Duration = Duration::from_secs(4);

/// The id the hub shows a sign-in by and ends it by (`sessionId` in
/// cloud/worker/src/account-sessions.js): the first 16 hex of the token's
/// SHA-256, for a Krate session and a GitHub token alike. It names the
/// session and cannot be turned back into the token.
pub fn session_id(token: &str) -> String {
    krate_bundle::sha256_hex(token.as_bytes())[..16].to_string()
}

/// Ask `hub` to end the sign-in `token` is. Never fails and never says
/// anything: offline, a hub slower than [`WAIT`], a session already ended,
/// or a refusal, and the session then ends at its own expiry.
pub fn end_on_hub(hub: &str, token: &str, user_agent: &str) {
    if token.trim().is_empty() {
        return;
    }
    let url = format!(
        "{}/account/sessions/{}",
        hub.trim_end_matches('/'),
        session_id(token)
    );
    // The hub's edge refuses requests without a real user agent.
    let _ = ureq::AgentBuilder::new()
        .timeout(WAIT)
        .user_agent(user_agent)
        .build()
        .delete(&url)
        .set("authorization", &format!("Bearer {token}"))
        .call();
}

/// Sign out: the hub ends the sign-in `token` is, then `kept` (the file
/// that holds it) is removed, whatever the hub answered.
pub fn sign_out(kept: &Path, token: Option<&str>, hub: &str, user_agent: &str) {
    if let Some(token) = token {
        end_on_hub(hub, token, user_agent);
    }
    let _ = std::fs::remove_file(kept);
}

/// A sign-in over another one ends the one it replaced (K-1560): writing
/// the new token over account.json left the old one working on the hub for
/// good, with nothing on the phone that could end it any more. `was` is
/// ended with its own token as the proof, so the new sign-in never can be;
/// the same token again, or no earlier sign-in, ends nothing. It runs on its
/// own thread, so the new sign-in never waits on the hub.
pub fn end_replaced(
    hub: &str,
    was: Option<&str>,
    now: &str,
    user_agent: &str,
) -> Option<std::thread::JoinHandle<()>> {
    let was = was.filter(|was| !was.trim().is_empty() && *was != now)?;
    let (hub, was, user_agent) = (hub.to_string(), was.to_string(), user_agent.to_string());
    Some(std::thread::spawn(move || {
        end_on_hub(&hub, &was, &user_agent)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    #[derive(Debug, Clone)]
    struct Seen {
        line: String,
        authorization: String,
        file_was_there: bool,
    }

    /// A stand-in hub answering `status` (never answering for `None`) that
    /// records what it got and whether `file` was still there then.
    fn hub(status: Option<u16>, file: PathBuf) -> (String, Arc<Mutex<Vec<Seen>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && head.len() < 16 * 1024 {
                    match stream.read(&mut byte) {
                        Ok(1) => head.push(byte[0]),
                        _ => break,
                    }
                }
                let text = String::from_utf8_lossy(&head).to_string();
                let authorization = text
                    .lines()
                    .find_map(|l| {
                        let (name, value) = l.split_once(':')?;
                        name.eq_ignore_ascii_case("authorization")
                            .then(|| value.trim().to_string())
                    })
                    .unwrap_or_default();
                log.lock().unwrap().push(Seen {
                    line: text.lines().next().unwrap_or("").to_string(),
                    authorization,
                    file_was_there: file.exists(),
                });
                match status {
                    Some(code) => {
                        let body = "{}";
                        let _ = stream.write_all(
                            format!(
                                "HTTP/1.1 {code} X\r\ncontent-type: application/json\r\n\
                                 content-length: {}\r\nconnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        );
                    }
                    None => std::thread::sleep(Duration::from_secs(30)),
                }
            }
        });
        (url, seen)
    }

    fn kept_with(token: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("dir");
        let file = dir.path().join("account.json");
        std::fs::write(
            &file,
            serde_json::json!({ "login": "ada", "token": token }).to_string(),
        )
        .unwrap();
        (dir, file)
    }

    #[test]
    fn the_id_is_the_hubs() {
        // What sessionId() in cloud/worker/src/account-sessions.js answers
        // for these tokens (run under node, 2026-12-23).
        assert_eq!(session_id("krs_example"), "a6dbd44d8920d292");
        assert_eq!(session_id("gho_k1558_phone"), "84faeaffe646916a");
    }

    #[test]
    fn signing_out_ends_the_session_on_the_hub_first() {
        for token in ["krs_k1558_phone", "gho_k1558_phone"] {
            let (_dir, file) = kept_with(token);
            let (url, seen) = hub(Some(200), file.clone());
            sign_out(&file, Some(token), &url, "Krate/test (Android)");
            assert!(!file.exists(), "still signed in on the phone");
            let seen = seen.lock().unwrap().clone();
            assert_eq!(seen.len(), 1, "{seen:?}");
            let id = &krate_bundle::sha256_hex(token.as_bytes())[..16];
            assert!(
                seen[0]
                    .line
                    .starts_with(&format!("DELETE /account/sessions/{id} ")),
                "the hub was not asked to end this session: {seen:?}"
            );
            assert_eq!(seen[0].authorization, format!("Bearer {token}"));
            assert!(
                seen[0].file_was_there,
                "the sign-in was forgotten before the hub was asked"
            );
        }
    }

    #[test]
    fn signing_out_is_done_here_whatever_the_hub_says() {
        // Refused.
        let (_dir, file) = kept_with("krs_refused");
        let (url, _) = hub(Some(401), file.clone());
        sign_out(&file, Some("krs_refused"), &url, "Krate/test (Android)");
        assert!(!file.exists(), "a refusing hub kept the person signed in");
        // Nothing there (nothing listens on port 9).
        let (_dir, file) = kept_with("krs_offline");
        sign_out(
            &file,
            Some("krs_offline"),
            "http://127.0.0.1:9",
            "Krate/test (Android)",
        );
        assert!(
            !file.exists(),
            "an unreachable hub kept the person signed in"
        );
        // A hub that holds the line and says nothing: a few seconds at most.
        let (_dir, file) = kept_with("krs_silent");
        let (url, seen) = hub(None, file.clone());
        let started = Instant::now();
        sign_out(&file, Some("krs_silent"), &url, "Krate/test (Android)");
        let took = started.elapsed();
        assert!(!file.exists(), "a silent hub kept the person signed in");
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(
            took < Duration::from_secs(10),
            "a silent hub held signing out for {took:?}"
        );
    }

    #[test]
    fn signing_in_over_a_sign_in_ends_the_one_it_replaced() {
        let (_dir, file) = kept_with("krs_k1560_now");
        let (url, seen) = hub(Some(200), file.clone());
        end_replaced(&url, Some("gho_k1560_was"), "krs_k1560_now", "Krate/test")
            .expect("the old sign-in is ended")
            .join()
            .unwrap();
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(
            seen[0].line.starts_with(&format!(
                "DELETE /account/sessions/{} ",
                session_id("gho_k1560_was")
            )),
            "the replaced sign-in was not ended: {seen:?}"
        );
        assert_eq!(seen[0].authorization, "Bearer gho_k1560_was");
        // Nothing to end: the same token, or no earlier sign-in.
        assert!(end_replaced(&url, Some("krs_k1560_now"), "krs_k1560_now", "t").is_none());
        assert!(end_replaced(&url, None, "krs_k1560_now", "t").is_none());
        assert!(end_replaced(&url, Some(" "), "krs_k1560_now", "t").is_none());
    }
}
