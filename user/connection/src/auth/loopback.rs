use std::io;
use std::net::{Ipv4Addr, TcpListener as StdTcpListener};
use std::str;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use fvm_user_protocol::ui::{Secret, SignInPages};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime;
use tokio::sync::oneshot;
use tokio::task::JoinSet;

/// How the sign-in in the browser came back.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) enum SignInEnd {
    /// The authorization code to exchange for tokens.
    Code(Secret),
    /// The OAuth error, such as `access_denied`, and its description; empty when not given.
    Denied { error: String, description: String },
}

/// The address on 127.0.0.1 the browser comes back to after the sign-in (RFC 8252).
pub(super) struct Listener {
    listener: StdTcpListener,
    port: u16,
}

impl Listener {
    /// Listens at a port the OS picks.
    pub(super) fn bind() -> io::Result<Self> {
        let listener = StdTcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        Ok(Self { listener, port })
    }

    /// `http://127.0.0.1:<port>`; the browser comes back to its path `/`.
    pub(super) fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Answers the browser's requests on a thread of its own until one ends the sign-in, and
    /// gives that end to `deliver` after the listener and every connection were closed.
    pub(super) fn wait(
        self,
        state: String,
        pages: SignInPages,
        deliver: impl FnOnce(SignInEnd) + Send + 'static,
    ) -> io::Result<SignInWait> {
        let runtime = runtime::Builder::new_current_thread().enable_io().build()?;
        self.listener.set_nonblocking(true)?;
        let listener = {
            let _entered = runtime.enter();
            TcpListener::from_std(self.listener)?
        };
        let (stop, stopped) = oneshot::channel();
        let thread = thread::Builder::new()
            .name("fvm-sign-in-wait".to_owned())
            .spawn(move || {
                let end = runtime.block_on(async {
                    tokio::select! {
                        end = serve(listener, state, pages) => Some(end),
                        _ = stopped => None,
                    }
                });
                drop(runtime);
                if let Some(end) = end {
                    deliver(end);
                }
            })?;
        Ok(SignInWait { stop, thread })
    }
}

/// The wait for the browser's redirect.
pub(super) struct SignInWait {
    stop: oneshot::Sender<()>,
    thread: JoinHandle<()>,
}

impl SignInWait {
    /// Ends the wait and returns once its thread ended. `deliver` was called before, or never is.
    pub(super) fn stop(self) {
        let _ = self.stop.send(());
        self.thread
            .join()
            .expect("the wait for the sign-in does not panic");
    }
}

/// What a request means for the sign-in.
enum Judgement {
    End(SignInEnd),
    Invalid,
    NotFound,
}

/// Answers each connection on a task of its own, as browsers open connections that never send
/// anything, until one ends the sign-in.
async fn serve(listener: TcpListener, state: String, pages: SignInPages) -> SignInEnd {
    let state = Arc::<str>::from(state);
    let pages = Arc::new(pages);
    let mut answers = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                if let Ok((stream, _)) = accepted {
                    answers.spawn(answer(stream, Arc::clone(&state), Arc::clone(&pages)));
                }
            }
            Some(answered) = answers.join_next() => {
                if let Ok(Some(end)) = answered {
                    return end;
                }
            }
        }
    }
}

/// Reads one request head, answers it and closes the connection.
async fn answer(
    mut stream: TcpStream,
    state: Arc<str>,
    pages: Arc<SignInPages>,
) -> Option<SignInEnd> {
    let mut head = Vec::new();
    let mut buffer = [0; 2048];
    while !head.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
        match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => return None,
            Ok(count) => head.extend_from_slice(&buffer[..count]),
        }
    }
    let judgement = judge(&head, &state);
    let _ = stream.write_all(&response(&judgement, &pages)).await;
    let _ = stream.shutdown().await;
    match judgement {
        Judgement::End(end) => Some(end),
        Judgement::Invalid | Judgement::NotFound => None,
    }
}

/// Judges a request head by its request line; header fields are not needed.
fn judge(head: &[u8], state: &str) -> Judgement {
    let Some((method, path, query)) = request_line(head) else {
        return Judgement::Invalid;
    };
    if path != "/" {
        return Judgement::NotFound;
    }
    let value = |name: &str| {
        form_urlencoded::parse(query.as_bytes())
            .find(|(own, _)| own == name)
            .map(|(_, value)| value.into_owned())
    };
    if method != "GET" || value("state").as_deref() != Some(state) {
        return Judgement::Invalid;
    }
    if let Some(error) = value("error") {
        return Judgement::End(SignInEnd::Denied {
            error,
            description: value("error_description").unwrap_or_default(),
        });
    }
    match value("code") {
        Some(code) => Judgement::End(SignInEnd::Code(Secret::new(code))),
        None => Judgement::Invalid,
    }
}

/// The method, the path and the query of an HTTP/1.x request line in ASCII whose target starts
/// with `/`.
fn request_line(head: &[u8]) -> Option<(&str, &str, &str)> {
    let end = head.windows(2).position(|bytes| bytes == b"\r\n")?;
    let line = str::from_utf8(&head[..end])
        .ok()
        .filter(|line| line.is_ascii())?;
    let parts: Vec<&str> = line.split(' ').collect();
    let [method, target, version] = parts[..] else {
        return None;
    };
    if method.is_empty() || !target.starts_with('/') || !version.starts_with("HTTP/1.") {
        return None;
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    Some((method, path, query))
}

fn response(judgement: &Judgement, pages: &SignInPages) -> Vec<u8> {
    match judgement {
        Judgement::End(SignInEnd::Code(_)) => page(200, "OK", &pages.completed),
        Judgement::End(SignInEnd::Denied { .. }) => page(200, "OK", &pages.not_completed),
        Judgement::Invalid => page(400, "Bad Request", &pages.invalid),
        Judgement::NotFound => page(404, "Not Found", "Not Found"),
    }
}

/// A complete HTTP answer with a small HTML page that shows `message`.
fn page(status: u16, reason: &str, message: &str) -> Vec<u8> {
    let body = format!(
        "<!doctype html>\n\
         <html><head><meta charset=\"utf-8\"><title>FortiVPNManager</title></head>\n\
         <body style=\"font-family: -apple-system, sans-serif; margin: 3em;\"><p>{}</p></body></html>\n",
        escape_html(message)
    );
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    [head.into_bytes(), body.into_bytes()].concat()
}

fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests;
