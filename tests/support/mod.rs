//! A minimal client, and a real server to compare with.
#![allow(dead_code)] // Not every test uses everything.
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::Duration,
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reply {
    /// Anything that fits in a line, with its type.
    Line(String),
    Bulk(String),
    /// Anything with several elements, with its type.
    Many(char, Vec<Reply>),
}

impl Reply {
    /// Forgets the order of the elements at every level.
    pub fn sorted(self) -> Self {
        let Self::Many(kind, items) = self else {
            return self;
        };
        let mut items: Vec<_> = items.into_iter().map(Self::sorted).collect();
        items.sort();
        Self::Many(kind, items)
    }
}

pub fn line(text: &str) -> Reply {
    Reply::Line(text.into())
}

pub fn bulk(text: &str) -> Reply {
    Reply::Bulk(text.into())
}

pub fn array(items: &[&str]) -> Reply {
    Reply::Many('*', items.iter().map(|item| bulk(item)).collect())
}

pub struct Client(pub BufReader<TcpStream>);

impl Client {
    pub fn connect(address: SocketAddr) -> Self {
        let stream = TcpStream::connect(address).unwrap();
        stream.set_nodelay(true).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        Self(BufReader::new(stream))
    }

    /// Sends words separated by spaces, and waits for the reply.
    pub fn run(&mut self, command: &str) -> Reply {
        self.send(&command.split(' ').collect::<Vec<_>>());
        self.receive()
    }

    pub fn send(&mut self, arguments: &[&str]) {
        let mut request = format!("*{}\r\n", arguments.len()).into_bytes();
        for argument in arguments {
            write!(request, "${}\r\n{argument}\r\n", argument.len()).unwrap();
        }
        self.0.get_mut().write_all(&request).unwrap();
    }

    pub fn receive(&mut self) -> Reply {
        let mut line = String::new();
        self.0.read_line(&mut line).unwrap();
        let line = line.trim_end();
        assert!(!line.is_empty(), "the connection was closed");
        let (kind, length) = line.split_at(1);
        let Ok(length) = length.parse::<usize>() else {
            return Reply::Line(line.into());
        };
        match kind {
            "$" => {
                let mut data = vec![0; length + 2];
                self.0.read_exact(&mut data).unwrap();
                data.truncate(length);
                Reply::Bulk(String::from_utf8_lossy(&data).into_owned())
            }
            "*" | "~" | ">" | "%" => {
                let length = if kind == "%" { length * 2 } else { length };
                let items = (0..length).map(|_| self.receive()).collect();
                Reply::Many(kind.chars().next().unwrap(), items)
            }
            _ => Reply::Line(line.into()),
        }
    }

    /// Whether the server closes the connection.
    pub fn is_closed(&mut self) -> bool {
        !matches!(self.0.read(&mut [0]), Ok(1..))
    }
}

pub struct RealServer {
    process: Child,
    pub address: SocketAddr,
}

impl RealServer {
    /// Runs `$VALKEY_SERVER`, or `valkey-server` if it is not set.
    pub fn start() -> Self {
        let program = env::var("VALKEY_SERVER").unwrap_or_else(|_| "valkey-server".into());
        // Another program can take the free port first. The server then exits, and
        // it is started again on a different one.
        for _ in 0..5 {
            let address = TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap();
            let mut process = Command::new(&program)
                .args(["--bind", "127.0.0.1", "--save", "", "--port"])
                .arg(address.port().to_string())
                .stdout(Stdio::null())
                .spawn()
                .unwrap_or_else(|error| panic!("cannot run {program}: {error}"));
            for _ in 0..200 {
                sleep(Duration::from_millis(25));
                if process.try_wait().unwrap().is_some() {
                    break;
                }
                if TcpStream::connect(address).is_ok() {
                    return Self { process, address };
                }
            }
            let _ = process.kill();
            let _ = process.wait();
        }
        panic!("{program} did not start");
    }
}

impl Drop for RealServer {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
