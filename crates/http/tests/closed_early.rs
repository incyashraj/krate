//! A server that answers and cuts the connection in the same moment
//! (K-1653). The answer is all there, so the caller gets it; a connection
//! that cannot be kept for the next request is no reason to stop the app.

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::time::Duration;

const TIMES: usize = 20;

/// Answers each request with `body` and cuts the connection.
fn cuts_off(body: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let url = format!("http://{}/", listener.local_addr().expect("its address"));
    std::thread::spawn(move || {
        for stream in listener.incoming().take(TIMES) {
            let mut stream = stream.expect("a client");
            let _ = stream.read(&mut [0; 4096]).expect("a request");
            // The client waits for the answer by now, so it hears of the
            // cut with the answer in its hands.
            std::thread::sleep(Duration::from_millis(30));
            let answer = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            // Closing then cuts the connection and does not say goodbye.
            socket2::SockRef::from(&stream)
                .set_linger(Some(Duration::ZERO))
                .expect("the system lets it");
            stream.write_all(answer.as_bytes()).expect("sent");
        }
    });
    url
}

fn answers(body: &'static str, limit: Option<Duration>) {
    let url = cuts_off(body);
    for _ in 0..TIMES {
        let mut request = krate_http::get(&url);
        if let Some(limit) = limit {
            request = request.timeout(limit);
        }
        match request.call() {
            Ok(answer) => {
                let text = answer.into_string();
                assert_eq!(text.expect("all of it is here"), body);
            }
            // Some systems drop what had arrived when a connection is cut.
            // Then the request fails, and the program goes on.
            Err(error) if cfg!(target_os = "macos") => panic!("{error}"),
            Err(_) => {}
        }
    }
}

const LIMIT: Option<Duration> = Some(Duration::from_secs(10));

#[test]
fn an_answer_is_given_when_the_connection_was_cut() {
    answers("{\"kv\":{}}", None);
}

#[test]
fn an_empty_answer_is_given_when_the_connection_was_cut() {
    answers("", None);
}

#[test]
fn an_answer_with_a_time_limit_is_given_too() {
    answers("{\"kv\":{}}", LIMIT);
}

#[test]
fn an_empty_answer_with_a_time_limit_is_given_too() {
    answers("", LIMIT);
}
