//! A TCP relay in front of a plain-http server, to break a connection where a test needs it: in
//! the middle of an upload or a download, between a request and its reply, or altogether.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Default)]
struct Plan {
    /// The server is gone: new connections close at once.
    down: bool,
    /// Bytes left before the server goes away, towards the server and towards the client.
    up_left: Option<usize>,
    down_left: Option<usize>,
    /// Requests left before one gets its connection dropped.
    drop_in: Option<usize>,
    /// The next request with this method and this in its first line gets through, but its reply
    /// does not.
    lose_reply: Option<(String, String)>,
    /// Whether an armed break has happened.
    fired: bool,
}

#[derive(Clone)]
pub struct Proxy {
    pub port: u16,
    plan: Arc<Mutex<Plan>>,
}

impl Proxy {
    pub fn start(upstream: String) -> Proxy {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let plan = Arc::new(Mutex::new(Plan::default()));
        let p = plan.clone();
        thread::spawn(move || {
            for client in l.incoming().flatten() {
                if p.lock().unwrap().down {
                    continue;
                }
                let Ok(server) = TcpStream::connect(&upstream) else {
                    continue;
                };
                relay(client, server, p.clone());
            }
        });
        Proxy { port, plan }
    }

    /// The server goes away after `n` more bytes sent to it.
    pub fn cut_upload_after(&self, n: usize) {
        let mut p = self.plan.lock().unwrap();
        (p.up_left, p.fired) = (Some(n), false);
    }

    /// The server goes away after `n` more bytes received from it.
    pub fn cut_download_after(&self, n: usize) {
        let mut p = self.plan.lock().unwrap();
        (p.down_left, p.fired) = (Some(n), false);
    }

    pub fn drop_request(&self, n: usize) {
        self.plan.lock().unwrap().drop_in = Some(n);
    }

    pub fn lose_reply_to(&self, method: &str, holding: &str) {
        let mut p = self.plan.lock().unwrap();
        let wanted = (method.to_string(), holding.to_string());
        (p.lose_reply, p.fired) = (Some(wanted), false);
    }

    pub fn fired(&self) -> bool {
        self.plan.lock().unwrap().fired
    }

    pub fn heal(&self) {
        *self.plan.lock().unwrap() = Plan::default();
    }
}

fn is_request(chunk: &[u8]) -> bool {
    ["GET ", "PUT ", "DELETE ", "MOVE ", "MKCOL ", "PROPFIND "]
        .iter()
        .any(|m| chunk.starts_with(m.as_bytes()))
}

fn relay(client: TcpStream, server: TcpStream, plan: Arc<Mutex<Plan>>) {
    let mute = Arc::new(Mutex::new(false));
    for up in [true, false] {
        let (mut from, mut to) = if up {
            (client.try_clone().unwrap(), server.try_clone().unwrap())
        } else {
            (server.try_clone().unwrap(), client.try_clone().unwrap())
        };
        let (plan, mute) = (plan.clone(), mute.clone());
        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                let n = match from.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let chunk = &buf[..n];
                let (send, stop) = {
                    let mut p = plan.lock().unwrap();
                    if p.down {
                        (0, true)
                    } else if up {
                        let mut send = (n, false);
                        if is_request(chunk) {
                            if p.drop_in == Some(0) {
                                p.drop_in = None;
                                send = (0, true);
                            } else if let Some(d) = p.drop_in.as_mut() {
                                *d -= 1;
                            }
                            if p.lose_reply.as_ref().is_some_and(|(method, holding)| {
                                let line = chunk.split(|c| *c == b'\r').next().unwrap_or(b"");
                                let line = String::from_utf8_lossy(line);
                                line.starts_with(&format!("{method} "))
                                    && line.contains(holding.as_str())
                            }) {
                                p.lose_reply = None;
                                *mute.lock().unwrap() = true;
                            }
                        }
                        match p.up_left {
                            Some(left) if left < n => {
                                (p.up_left, p.down, p.fired) = (None, true, true);
                                (left, true)
                            }
                            Some(left) => {
                                p.up_left = Some(left - n);
                                send
                            }
                            None => send,
                        }
                    } else if std::mem::take(&mut *mute.lock().unwrap()) {
                        // Let the server finish what it was asked before the line drops.
                        p.fired = true;
                        (0, true)
                    } else {
                        match p.down_left {
                            Some(left) if left < n => {
                                (p.down_left, p.down, p.fired) = (None, true, true);
                                (left, true)
                            }
                            Some(left) => {
                                p.down_left = Some(left - n);
                                (n, false)
                            }
                            None => (n, false),
                        }
                    }
                };
                if send > 0 && to.write_all(&chunk[..send]).is_err() {
                    break;
                }
                if stop {
                    // What was relayed reaches the other side before the connection goes.
                    thread::sleep(Duration::from_millis(100));
                    break;
                }
            }
            let _ = from.shutdown(Shutdown::Both);
            let _ = to.shutdown(Shutdown::Both);
        });
    }
}
