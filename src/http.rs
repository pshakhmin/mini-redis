use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::store::Store;

/// Minimal HTTP server: only `/health` and a tiny `/` info endpoint.
pub fn serve(addr: &str, store: Arc<Mutex<Store>>) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let store = Arc::clone(&store);
                let _ = thread::Builder::new().spawn(move || handle(stream, store));
            }
            Err(err) => eprintln!("mini-redis: HTTP accept failed: {err}"),
        }
    }

    Ok(())
}

fn handle(mut stream: TcpStream, store: Arc<Mutex<Store>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut buf = [0u8; 8192];
    let read = match stream.read(&mut buf) {
        Ok(0) | Err(_) => return,
        Ok(read) => read,
    };

    let request = String::from_utf8_lossy(&buf[..read]);
    let mut request_line = request
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace();
    let method = request_line.next().unwrap_or_default();
    let path = request_line
        .next()
        .unwrap_or_default()
        .split('?')
        .next()
        .unwrap_or_default();

    let (status, content_type, body) = match (method, path) {
        ("GET", "/health") => ("200 OK", "text/plain; charset=utf-8", "ok\n".to_string()),
        ("GET", "/") => {
            let keys = store
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .dbsize();
            (
                "200 OK",
                "application/json",
                format!("{{\"service\":\"mini-redis\",\"keys\":{keys}}}\n"),
            )
        }
        ("GET", _) => (
            "404 Not Found",
            "text/plain; charset=utf-8",
            "not found\n".to_string(),
        ),
        _ => (
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            "method not allowed\n".to_string(),
        ),
    };

    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );

    let _ = stream.write_all(response.as_bytes());
    let _ = stream.shutdown(Shutdown::Both);
}
