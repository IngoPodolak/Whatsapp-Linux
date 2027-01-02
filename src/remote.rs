//! A second start talks to the running app over a socket in the user's runtime folder.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum Order {
    /// show the window; the token lets the desktop give it the focus
    Show(Option<String>),
    Quit,
}

/// Only inside XDG_RUNTIME_DIR: other users cannot reach that folder.
fn path() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("whatsapp-linux-app.sock"))
}

pub fn activation_token() -> Option<String> {
    ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .iter()
        .find_map(|k| std::env::var(k).ok())
        .filter(|t| !t.is_empty() && !t.contains('\n'))
}

fn encode(o: &Order) -> String {
    match o {
        Order::Show(t) => format!("show {}\n", t.as_deref().unwrap_or("")),
        Order::Quit => "quit\n".into(),
    }
}

fn decode(line: &str) -> Option<Order> {
    let line = line.trim_end();
    if line == "quit" {
        return Some(Order::Quit);
    }
    let t = line.strip_prefix("show")?.trim();
    Some(Order::Show((!t.is_empty()).then(|| t.to_string())))
}

pub fn send(o: Order) {
    // right after the login the running app may still be starting
    for _ in 0..20 {
        if let Some(mut s) = path().and_then(|p| UnixStream::connect(p).ok()) {
            let _ = s.write_all(encode(&o).as_bytes());
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Called with the single-instance lock held, so an existing socket is a leftover.
pub fn listen(f: impl Fn(Order) + Send + 'static) {
    let Some(p) = path() else { return };
    let _ = std::fs::remove_file(&p);
    let Ok(l) = UnixListener::bind(&p) else { return };
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            if BufReader::new(s.take(4096)).read_line(&mut line).is_ok() {
                if let Some(o) = decode(&line) {
                    f(o);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_survive_the_socket() {
        for o in [Order::Quit, Order::Show(None), Order::Show(Some("abc_TIME12".into()))] {
            assert_eq!(decode(&encode(&o)), Some(o));
        }
        assert_eq!(decode("nonsense"), None);
    }
}
