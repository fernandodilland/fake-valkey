//! The protocol that clients and servers speak.
use crate::number::format_double;
use std::io::{self, BufRead, Read};

/// The longest value that a real server accepts.
pub(crate) const MAX_BULK: usize = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Reply {
    Status(&'static str),
    Error(String),
    Int(i64),
    Double(f64),
    Bulk(Vec<u8>),
    Nil,
    /// What version 2 of the protocol has for a missing array.
    NilArray,
    Array(Vec<Reply>),
    Set(Vec<Reply>),
    Map(Vec<(Reply, Reply)>),
    /// Pairs that version 2 flattens and version 3 nests.
    Pairs(Vec<(Reply, Reply)>),
    /// Something that is sent without being asked for.
    Push(Vec<Reply>),
    /// Several replies to a single command, or none.
    Several(Vec<Reply>),
    /// There is nothing yet: try again for some seconds, or forever if it is
    /// zero.
    Wait(f64),
}

impl Reply {
    pub(crate) const OK: Self = Self::Status("OK");

    pub(crate) fn bulk(bytes: impl AsRef<[u8]>) -> Self {
        Self::Bulk(bytes.as_ref().to_vec())
    }

    /// A value that may be missing.
    pub(crate) fn maybe(bytes: Option<impl AsRef<[u8]>>) -> Self {
        bytes.map_or(Self::Nil, Self::bulk)
    }

    pub(crate) fn len(number: usize) -> Self {
        Self::Int(i64::try_from(number).unwrap_or(i64::MAX))
    }

    pub(crate) fn array<T: AsRef<[u8]>>(items: impl IntoIterator<Item = T>) -> Self {
        Self::Array(items.into_iter().map(Self::bulk).collect())
    }

    pub(crate) fn set<T: AsRef<[u8]>>(items: impl IntoIterator<Item = T>) -> Self {
        Self::Set(items.into_iter().map(Self::bulk).collect())
    }

    /// Writes the reply for a version of the protocol.
    pub(crate) fn write(&self, version: u8, out: &mut Vec<u8>) {
        let old = version < 3;
        let mut line = |kind: char, text: &str| {
            out.extend(format!("{kind}{text}\r\n").into_bytes());
        };
        match self {
            Self::Status(text) => line('+', text),
            Self::Error(text) => line('-', &text.replace(['\r', '\n'], " ")),
            Self::Int(number) => line(':', &number.to_string()),
            Self::Double(number) if old => Self::bulk(format_double(*number)).write(version, out),
            Self::Double(number) => line(',', &format_double(*number)),
            Self::Bulk(bytes) => {
                line('$', &bytes.len().to_string());
                out.extend(bytes);
                out.extend(b"\r\n");
            }
            Self::Nil if old => line('$', "-1"),
            Self::NilArray | Self::Wait(_) if old => line('*', "-1"),
            Self::Nil | Self::NilArray | Self::Wait(_) => line('_', ""),
            Self::Array(items) | Self::Set(items) | Self::Push(items) => {
                let kind = match self {
                    Self::Set(_) if !old => '~',
                    Self::Push(_) if !old => '>',
                    _ => '*',
                };
                line(kind, &items.len().to_string());
                for item in items {
                    item.write(version, out);
                }
            }
            Self::Map(pairs) | Self::Pairs(pairs) => {
                let nested = !old && matches!(self, Self::Pairs(_));
                match self {
                    _ if old => line('*', &(pairs.len() * 2).to_string()),
                    Self::Map(_) => line('%', &pairs.len().to_string()),
                    _ => line('*', &pairs.len().to_string()),
                }
                for (key, value) in pairs {
                    if nested {
                        out.extend(b"*2\r\n");
                    }
                    key.write(version, out);
                    value.write(version, out);
                }
            }
            Self::Several(replies) => {
                for reply in replies {
                    reply.write(version, out);
                }
            }
        }
    }
}

/// Reads a command. Returns nothing at the end of the connection.
pub(crate) fn read_command(input: &mut impl BufRead) -> io::Result<Option<Vec<Vec<u8>>>> {
    let Some(line) = read_line(input)? else {
        return Ok(None);
    };
    let Some(count) = line.strip_prefix(b"*") else {
        // Typed by hand, for example with telnet.
        let words = line
            .split(u8::is_ascii_whitespace)
            .filter(|word| !word.is_empty());
        return Ok(Some(words.map(<[u8]>::to_vec).collect()));
    };
    let count = length(count, 1024 * 1024).ok_or_else(|| invalid("invalid multibulk length"))?;
    let mut arguments = Vec::new();
    for _ in 0..count {
        let line = read_line(input)?.ok_or(io::ErrorKind::UnexpectedEof)?;
        let length = line.strip_prefix(b"$").and_then(|n| length(n, MAX_BULK));
        let length = length.ok_or_else(|| invalid("invalid bulk length"))?;
        let mut bytes = Vec::new();
        input
            .by_ref()
            .take(length as u64 + 2)
            .read_to_end(&mut bytes)?;
        if bytes.len() != length + 2 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        bytes.truncate(length);
        arguments.push(bytes);
    }
    Ok(Some(arguments))
}

fn length(digits: &[u8], limit: usize) -> Option<usize> {
    std::str::from_utf8(digits)
        .ok()?
        .parse()
        .ok()
        .filter(|n| *n <= limit)
}

fn read_line(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    input
        .by_ref()
        .take(64 * 1024)
        .read_until(b'\n', &mut line)?;
    if line.is_empty() {
        return Ok(None);
    }
    if line.pop() != Some(b'\n') {
        return Err(invalid("too big inline request"));
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Ok(Some(line))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
