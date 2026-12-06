mod command;
mod http;
mod resp;
mod store;

use std::env;
use std::io::{BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use store::Store;

fn main() -> ExitCode {
    if env::args().skip(1).any(|arg| arg == "--health") {
        return ExitCode::from(if healthcheck() { 0 } else { 1 });
    }

    let redis_addr = env::var("REDIS_ADDR").unwrap_or_else(|_| "0.0.0.0:6379".to_string());
    let http_addr = env::var("HTTP_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());

    let store = Arc::new(Mutex::new(Store::new()));

    let listener = match TcpListener::bind(&redis_addr) {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("mini-redis: cannot bind RESP listener on {redis_addr}: {err}");
            return ExitCode::FAILURE;
        }
    };

    eprintln!("mini-redis: RESP on {redis_addr}, HTTP on {http_addr}");

    let store_for_resp = Arc::clone(&store);
    thread::Builder::new()
        .name("resp".to_string())
        .spawn(move || accept_loop(listener, store_for_resp))
        .expect("spawn RESP thread");

    if let Err(err) = http::serve(&http_addr, store) {
        eprintln!("mini-redis: HTTP server stopped: {err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

fn accept_loop(listener: TcpListener, store: Arc<Mutex<Store>>) {
    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let store = Arc::clone(&store);
                let _ = thread::Builder::new().spawn(move || handle_client(stream, store));
            }
            Err(err) => eprintln!("mini-redis: accept failed: {err}"),
        }
    }
}

fn handle_client(mut stream: TcpStream, store: Arc<Mutex<Store>>) {
    let _ = stream.set_nodelay(true);

    let reader_stream = match stream.try_clone() {
        Ok(stream) => stream,
        Err(_) => return,
    };
    let mut reader = BufReader::new(reader_stream);

    loop {
        match resp::read_request(&mut reader) {
            Ok(Some(args)) => {
                if args.is_empty() {
                    continue;
                }
                if args[0].eq_ignore_ascii_case(b"QUIT") {
                    let _ = stream.write_all(b"+OK\r\n");
                    break;
                }
                let reply = command::execute(&store, &args);
                if stream.write_all(&reply).is_err() {
                    break;
                }
            }
            Ok(None) => break,
            Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
                let _ = stream.write_all(b"-ERR Protocol error\r\n");
                break;
            }
            Err(_) => break,
        }
    }
}

/// Used by the container healthcheck: asks the local HTTP server for `/health`.
fn healthcheck() -> bool {
    let http_addr = env::var("HTTP_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let port = http_addr.rsplit(':').next().unwrap_or("8080");
    let target = format!("127.0.0.1:{port}");

    let addr = match target
        .to_socket_addrs()
        .ok()
        .and_then(|mut addrs| addrs.next())
    {
        Some(addr) => addr,
        None => return false,
    };

    let mut stream = match TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
        Ok(stream) => stream,
        Err(_) => return false,
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let request = b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    if stream.write_all(request).is_err() {
        return false;
    }

    let mut response = String::new();
    if stream.read_to_string(&mut response).is_err() {
        return false;
    }

    response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200")
}
