use std::io::{Read as _, Write as _};
use std::net::{Shutdown, TcpStream as StdTcpStream};
use std::sync::mpsc;

use super::*;

const STATE: &str = "st-ate_1";

struct Started {
    port: u16,
    wait: SignInWait,
    ends: mpsc::Receiver<SignInEnd>,
}

fn start() -> Started {
    let listener = Listener::bind().unwrap();
    let port = listener.listener.local_addr().unwrap().port();
    let pages = SignInPages {
        completed: "Done & closed".to_owned(),
        not_completed: "Not completed".to_owned(),
        invalid: "<b>\"Invalid\"</b> 'x'".to_owned(),
    };
    let (delivered, ends) = mpsc::channel();
    let wait = listener
        .wait(STATE.to_owned(), pages, move |end| {
            delivered.send(end).unwrap();
        })
        .unwrap();
    Started { port, wait, ends }
}

fn connect(port: u16) -> StdTcpStream {
    StdTcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap()
}

fn ask(port: u16, parts: &[&[u8]]) -> String {
    let mut stream = connect(port);
    for part in parts {
        stream.write_all(part).unwrap();
    }
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

fn get(port: u16, target: &str) -> String {
    let head = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    ask(port, &[head.as_bytes()])
}

fn status_line(answer: &str) -> &str {
    answer.split_once("\r\n").unwrap().0
}

fn body(answer: &str) -> &str {
    answer.split_once("\r\n\r\n").unwrap().1
}

fn paragraph(answer: &str) -> &str {
    let (_, rest) = body(answer).split_once("<p>").unwrap();
    rest.split_once("</p>").unwrap().0
}

fn assert_invalid(answer: &str) {
    assert_eq!(status_line(answer), "HTTP/1.1 400 Bad Request");
    assert_eq!(
        paragraph(answer),
        "&lt;b&gt;&quot;Invalid&quot;&lt;/b&gt; &#39;x&#39;"
    );
}

fn stop_without_end(started: Started) {
    started.wait.stop();
    assert!(started.ends.recv().is_err());
}

#[test]
fn the_redirect_uri_names_the_port() {
    let listener = Listener::bind().unwrap();
    assert_eq!(
        listener.redirect_uri(),
        format!(
            "http://127.0.0.1:{}",
            listener.listener.local_addr().unwrap().port()
        )
    );
}

#[test]
fn a_code_ends_the_sign_in() {
    let started = start();
    let answer = get(
        started.port,
        "/?state=st-ate_1&code=4%2F0Ab-cd_EF+x&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fgmail.modify",
    );
    assert_eq!(status_line(&answer), "HTTP/1.1 200 OK");
    assert_eq!(paragraph(&answer), "Done &amp; closed");
    assert_eq!(
        started.ends.recv().unwrap(),
        SignInEnd::Code(Secret::new("4/0Ab-cd_EF x".to_owned()))
    );
    started.wait.stop();
}

#[test]
fn a_state_mismatch_is_invalid() {
    let started = start();
    for target in [
        "/?code=abc",
        "/?state=other&code=abc",
        "/?state=st-ate_1x&code=abc",
        "/?state=&code=abc",
        "/?state=other&state=st-ate_1&code=abc",
        "/?error=access_denied&state=other",
    ] {
        assert_invalid(&get(started.port, target));
    }
    stop_without_end(started);
}

#[test]
fn access_denied_does_not_complete_the_sign_in() {
    let started = start();
    let answer = get(started.port, "/?error=access_denied&state=st-ate_1");
    assert_eq!(status_line(&answer), "HTTP/1.1 200 OK");
    assert_eq!(paragraph(&answer), "Not completed");
    assert_eq!(
        started.ends.recv().unwrap(),
        SignInEnd::Denied {
            error: "access_denied".to_owned(),
            description: String::new(),
        }
    );
    started.wait.stop();
}

#[test]
fn another_error_comes_with_its_description() {
    let started = start();
    let answer = get(
        started.port,
        "/?state=st-ate_1&error=server_error&error_description=Try+again%21&code=abc",
    );
    assert_eq!(paragraph(&answer), "Not completed");
    assert_eq!(
        started.ends.recv().unwrap(),
        SignInEnd::Denied {
            error: "server_error".to_owned(),
            description: "Try again!".to_owned(),
        }
    );
    started.wait.stop();
}

#[test]
fn another_path_is_not_found() {
    let started = start();
    for target in ["/favicon.ico", "/callback?state=st-ate_1&code=abc"] {
        let answer = get(started.port, target);
        assert_eq!(status_line(&answer), "HTTP/1.1 404 Not Found");
        assert_eq!(paragraph(&answer), "Not Found");
    }
    stop_without_end(started);
}

#[test]
fn malformed_requests_are_invalid() {
    let started = start();
    let heads: [&[u8]; 9] = [
        b"\r\n\r\n",
        b"GET\r\n\r\n",
        b"GET / \r\n\r\n",
        b"GET /?state=st-ate_1&code=abc  HTTP/1.1\r\n\r\n",
        b"GET http://127.0.0.1/?state=st-ate_1&code=abc HTTP/1.1\r\n\r\n",
        b"GET /?state=st-ate_1&code=abc HTTP/2\r\n\r\n",
        b"POST /?state=st-ate_1&code=abc HTTP/1.1\r\n\r\n",
        b"GET /?state=st-ate_1&code=\xFF HTTP/1.1\r\n\r\n",
        b"GET /?state=st-ate_1 HTTP/1.1\r\n\r\n",
    ];
    for head in heads {
        assert_invalid(&ask(started.port, &[head]));
    }
    assert_invalid(&ask(
        started.port,
        &["GET /?state=st-ate_1&code=\u{D55C} HTTP/1.1\r\n\r\n".as_bytes()],
    ));
    stop_without_end(started);
}

#[test]
fn a_head_over_several_reads() {
    let started = start();
    let head = format!(
        "GET /?state=st-ate_1&code=abc HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Fill: {}\r\n\r\n",
        "a".repeat(64 * 1024)
    );
    let (first, second) = head.as_bytes().split_at(head.len() - 3);
    let answer = ask(started.port, &[first, second]);
    assert_eq!(status_line(&answer), "HTTP/1.1 200 OK");
    assert_eq!(
        started.ends.recv().unwrap(),
        SignInEnd::Code(Secret::new("abc".to_owned()))
    );
    started.wait.stop();
}

#[test]
fn a_good_request_ends_the_wait() {
    let started = start();
    let answer = get(started.port, "/?state=st-ate_1&code=abc");
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    let fields: Vec<&str> = head.split("\r\n").collect();
    assert_eq!(
        fields,
        [
            "HTTP/1.1 200 OK",
            "Content-Type: text/html; charset=utf-8",
            &format!("Content-Length: {}", body.len()),
            "Cache-Control: no-store",
            "Referrer-Policy: no-referrer",
            "Connection: close",
        ]
    );
    assert_eq!(paragraph(&answer), "Done &amp; closed");
    assert_eq!(
        started.ends.recv().unwrap(),
        SignInEnd::Code(Secret::new("abc".to_owned()))
    );
    started.wait.stop();
}

#[test]
fn a_bad_request_then_a_good_one() {
    let started = start();
    assert_invalid(&get(started.port, "/?state=other&code=abc"));
    let answer = get(started.port, "/?state=st-ate_1&code=abc");
    assert_eq!(status_line(&answer), "HTTP/1.1 200 OK");
    assert_eq!(
        started.ends.recv().unwrap(),
        SignInEnd::Code(Secret::new("abc".to_owned()))
    );
    started.wait.stop();
}

#[test]
fn an_idle_connection_closed_before_the_good_request() {
    let started = start();
    let mut redirect = connect(started.port);
    let mut idle = connect(started.port);
    idle.shutdown(Shutdown::Write).unwrap();
    assert_eq!(idle.read(&mut [0; 1]).unwrap(), 0);
    redirect
        .write_all(b"GET /?state=st-ate_1&code=abc HTTP/1.1\r\n\r\n")
        .unwrap();
    assert_eq!(
        started.ends.recv().unwrap(),
        SignInEnd::Code(Secret::new("abc".to_owned()))
    );
    started.wait.stop();
}

#[test]
fn stop_closes_an_idle_connection() {
    let started = start();
    let mut idle = connect(started.port);
    assert_invalid(&get(started.port, "/?state=other&code=abc"));
    stop_without_end(started);
    assert_eq!(idle.read(&mut [0; 1]).unwrap(), 0);
}
