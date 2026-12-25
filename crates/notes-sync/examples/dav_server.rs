//! The test WebDAV server as a program, for the GUI scripts: `dav_server FOLDER PORT USER PASSWORD`.
//! Serves FOLDER at http://127.0.0.1:PORT/dav/ until killed. Never point it at real files.

#[path = "../tests/davserver/mod.rs"]
mod davserver;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [root, port, user, pass] = a.as_slice() else {
        eprintln!("usage: dav_server FOLDER PORT USER PASSWORD");
        std::process::exit(2);
    };
    let port: u16 = port.parse().unwrap_or(0);
    let s = davserver::DavServer::start_on(std::path::Path::new(root), port, user, pass);
    println!("{}", s.url());
    loop {
        std::thread::park();
    }
}
