use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::store::Store;

/// Executes one command and returns raw RESP bytes.
pub fn execute(store: &Arc<Mutex<Store>>, args: &[Vec<u8>]) -> Vec<u8> {
    let name = args[0].to_ascii_uppercase();
    let mut store = store
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    match name.as_slice() {
        b"PING" => {
            if args.len() > 2 {
                arity("ping")
            } else if args.len() == 2 {
                bulk(&args[1])
            } else {
                simple("PONG")
            }
        }
        b"ECHO" => {
            if args.len() != 2 {
                arity("echo")
            } else {
                bulk(&args[1])
            }
        }
        b"SET" => cmd_set(&mut store, args),
        b"GET" => {
            if args.len() != 2 {
                return arity("get");
            }
            match key(&args[1]) {
                Some(key) => match store.get(&key) {
                    Some(value) => bulk(&value),
                    None => nil(),
                },
                None => error("key must be valid UTF-8"),
            }
        }
        b"DEL" => {
            if args.len() < 2 {
                return arity("del");
            }
            let mut deleted = 0;
            for arg in &args[1..] {
                if let Some(key) = key(arg) {
                    if store.del(&key) {
                        deleted += 1;
                    }
                }
            }
            integer(deleted)
        }
        b"EXISTS" => {
            if args.len() < 2 {
                return arity("exists");
            }
            let mut found = 0;
            for arg in &args[1..] {
                if let Some(key) = key(arg) {
                    if store.exists(&key) {
                        found += 1;
                    }
                }
            }
            integer(found)
        }
        b"INCR" => {
            if args.len() != 2 {
                return arity("incr");
            }
            match key(&args[1]) {
                Some(key) => match store.incr(&key) {
                    Ok(value) => integer(value),
                    Err(message) => error(&message),
                },
                None => error("key must be valid UTF-8"),
            }
        }
        b"TTL" => {
            if args.len() != 2 {
                return arity("ttl");
            }
            match key(&args[1]) {
                Some(key) => integer(store.ttl(&key)),
                None => error("key must be valid UTF-8"),
            }
        }
        b"TYPE" => {
            if args.len() != 2 {
                return arity("type");
            }
            match key(&args[1]) {
                Some(key) => simple(if store.exists(&key) { "string" } else { "none" }),
                None => error("key must be valid UTF-8"),
            }
        }
        b"DBSIZE" => integer(store.dbsize() as i64),
        b"FLUSHDB" => {
            store.flush();
            simple("OK")
        }
        // Some clients probe COMMAND on connect; an empty array is enough.
        b"COMMAND" => b"*0\r\n".to_vec(),
        _ => error(&format!(
            "unknown command '{}'",
            String::from_utf8_lossy(&args[0])
        )),
    }
}

fn cmd_set(store: &mut Store, args: &[Vec<u8>]) -> Vec<u8> {
    if args.len() < 3 {
        return arity("set");
    }

    let key = match key(&args[1]) {
        Some(key) => key,
        None => return error("key must be valid UTF-8"),
    };
    let value = args[2].clone();

    let mut ttl = None;
    let mut index = 3;
    while index < args.len() {
        let option = args[index].to_ascii_uppercase();
        match option.as_slice() {
            b"EX" | b"PX" => {
                if index + 1 >= args.len() {
                    return syntax_error();
                }
                let amount = match parse_positive(&args[index + 1]) {
                    Some(amount) => amount,
                    None => return error("invalid expire time in 'set' command"),
                };
                ttl = Some(if option == b"EX" {
                    Duration::from_secs(amount)
                } else {
                    Duration::from_millis(amount)
                });
                index += 2;
            }
            _ => return syntax_error(),
        }
    }

    store.set(key, value, ttl);
    simple("OK")
}

fn parse_positive(arg: &[u8]) -> Option<u64> {
    let value = std::str::from_utf8(arg).ok()?.parse::<u64>().ok()?;
    (value > 0).then_some(value)
}

fn key(arg: &[u8]) -> Option<String> {
    String::from_utf8(arg.to_vec()).ok()
}

fn arity(command: &str) -> Vec<u8> {
    error(&format!(
        "wrong number of arguments for '{command}' command"
    ))
}

fn syntax_error() -> Vec<u8> {
    error("syntax error")
}

fn simple(message: &str) -> Vec<u8> {
    format!("+{message}\r\n").into_bytes()
}

fn error(message: &str) -> Vec<u8> {
    format!("-ERR {message}\r\n").into_bytes()
}

fn integer(value: i64) -> Vec<u8> {
    format!(":{value}\r\n").into_bytes()
}

fn bulk(data: &[u8]) -> Vec<u8> {
    let mut out = format!("${}\r\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\r\n");
    out
}

fn nil() -> Vec<u8> {
    b"$-1\r\n".to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(store: &Arc<Mutex<Store>>, parts: &[&str]) -> String {
        let args: Vec<Vec<u8>> = parts.iter().map(|part| part.as_bytes().to_vec()).collect();
        String::from_utf8(execute(store, &args)).unwrap()
    }

    #[test]
    fn set_and_get() {
        let store = Arc::new(Mutex::new(Store::new()));
        assert_eq!(run(&store, &["SET", "a", "1"]), "+OK\r\n");
        assert_eq!(run(&store, &["GET", "a"]), "$1\r\n1\r\n");
        assert_eq!(run(&store, &["GET", "missing"]), "$-1\r\n");
    }

    #[test]
    fn ping_echo_and_incr() {
        let store = Arc::new(Mutex::new(Store::new()));
        assert_eq!(run(&store, &["PING"]), "+PONG\r\n");
        assert_eq!(run(&store, &["PING", "hi"]), "$2\r\nhi\r\n");
        assert_eq!(run(&store, &["ECHO", "hi"]), "$2\r\nhi\r\n");
        assert_eq!(run(&store, &["INCR", "n"]), ":1\r\n");
        assert_eq!(run(&store, &["INCR", "n"]), ":2\r\n");
    }

    #[test]
    fn set_with_expiry() {
        let store = Arc::new(Mutex::new(Store::new()));
        assert_eq!(run(&store, &["SET", "a", "1", "EX", "60"]), "+OK\r\n");
        let ttl = run(&store, &["TTL", "a"]);
        assert!(ttl == ":59\r\n" || ttl == ":60\r\n", "unexpected ttl {ttl}");
    }

    #[test]
    fn rejects_bad_requests() {
        let store = Arc::new(Mutex::new(Store::new()));
        assert!(run(&store, &["GET"]).starts_with("-ERR wrong number"));
        assert!(run(&store, &["NOPE"]).starts_with("-ERR unknown command"));
        assert!(run(&store, &["SET", "a", "1", "EX"]).starts_with("-ERR"));
    }
}
