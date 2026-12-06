use std::io::{self, BufRead};

pub const MAX_ARGS: usize = 1024;
pub const MAX_BULK: usize = 1024 * 1024;

/// Reads one client request: either a RESP array of bulk strings
/// (`*2\r\n$3\r\nGET\r\n$1\r\na\r\n`) or a plain inline command.
pub fn read_request<R: BufRead>(reader: &mut R) -> io::Result<Option<Vec<Vec<u8>>>> {
    loop {
        let mut first = [0u8; 1];
        if reader.read(&mut first)? == 0 {
            return Ok(None);
        }
        match first[0] {
            b'\r' | b'\n' => continue,
            b'*' => return read_array(reader),
            byte => return read_inline(reader, byte),
        }
    }
}

fn read_array<R: BufRead>(reader: &mut R) -> io::Result<Option<Vec<Vec<u8>>>> {
    let count: usize = read_line(reader)?
        .parse()
        .map_err(|_| protocol("invalid array length"))?;
    if count > MAX_ARGS {
        return Err(protocol("too many arguments"));
    }

    let mut args = Vec::with_capacity(count);
    for _ in 0..count {
        let line = read_line(reader)?;
        let size: usize = line
            .strip_prefix('$')
            .ok_or_else(|| protocol("expected a bulk string"))?
            .parse()
            .map_err(|_| protocol("invalid bulk string length"))?;
        if size > MAX_BULK {
            return Err(protocol("bulk string is too large"));
        }

        let mut data = vec![0u8; size];
        reader.read_exact(&mut data)?;

        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf)?;
        if &crlf != b"\r\n" {
            return Err(protocol("missing CRLF after a bulk string"));
        }

        args.push(data);
    }

    Ok(Some(args))
}

fn read_inline<R: BufRead>(reader: &mut R, first: u8) -> io::Result<Option<Vec<Vec<u8>>>> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "unexpected end of stream",
        ));
    }

    let mut raw = Vec::with_capacity(line.len() + 1);
    raw.push(first);
    raw.extend_from_slice(line.as_bytes());

    let args = raw
        .split(u8::is_ascii_whitespace)
        .filter(|part| !part.is_empty())
        .map(|part| part.to_vec())
        .collect();

    Ok(Some(args))
}

fn read_line<R: BufRead>(reader: &mut R) -> io::Result<String> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "unexpected end of stream",
        ));
    }
    if line.len() > 64 {
        return Err(protocol("protocol line is too long"));
    }
    while line.ends_with('\n') || line.ends_with('\r') {
        line.pop();
    }
    Ok(line)
}

fn protocol(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parses_bulk_array() {
        let input = b"*2\r\n$3\r\nGET\r\n$3\r\nkey\r\n";
        let mut reader = Cursor::new(&input[..]);
        let args = read_request(&mut reader).unwrap().unwrap();
        assert_eq!(args, vec![b"GET".to_vec(), b"key".to_vec()]);
    }

    #[test]
    fn parses_inline_command() {
        let input = b"SET key value\r\n";
        let mut reader = Cursor::new(&input[..]);
        let args = read_request(&mut reader).unwrap().unwrap();
        assert_eq!(
            args,
            vec![b"SET".to_vec(), b"key".to_vec(), b"value".to_vec()]
        );
    }

    #[test]
    fn returns_none_on_eof() {
        let input = b"";
        let mut reader = Cursor::new(&input[..]);
        assert!(read_request(&mut reader).unwrap().is_none());
    }

    #[test]
    fn rejects_huge_array() {
        let input = b"*5000\r\n";
        let mut reader = Cursor::new(&input[..]);
        assert!(read_request(&mut reader).is_err());
    }

    #[test]
    fn rejects_broken_bulk_string() {
        let input = b"*1\r\n$3\r\nab\r\n";
        let mut reader = Cursor::new(&input[..]);
        assert!(read_request(&mut reader).is_err());
    }
}
