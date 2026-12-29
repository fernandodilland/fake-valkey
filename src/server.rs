use crate::{
    commands,
    resp::{Reply, read_command},
    state::{Client, Session, State},
};
use std::{
    collections::BTreeSet,
    fmt,
    io::{self, BufReader, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::Duration,
};

/// A server that lives as long as this value.
pub struct FakeValkey {
    address: SocketAddr,
    shared: Arc<Shared>,
    listener: Option<thread::JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// Notified after every command and when the clock moves.
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl FakeValkey {
    /// Starts an empty server on a free local port.
    ///
    /// # Panics
    ///
    /// Panics if the system does not provide a port or a thread.
    #[must_use = "the server stops when it is dropped"]
    pub fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("no local port");
        let address = listener.local_addr().expect("no local address");
        let shared = Arc::new(Shared::default());
        let clients = Arc::clone(&shared);
        let listener = thread::Builder::new()
            .name("fake-valkey".into())
            .spawn(move || accept(&listener, &clients))
            .expect("no thread");
        Self {
            address,
            shared,
            listener: Some(listener),
        }
    }

    /// The address for client libraries, such as `redis://127.0.0.1:49152`.
    #[must_use]
    pub fn url(&self) -> String {
        format!("redis://{}", self.address)
    }

    /// The address it listens on.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Moves the clock of the server forward.
    ///
    /// Keys expire and blocked commands time out as if the time had passed. The
    /// clock also runs on its own, at normal speed.
    pub fn advance(&self, time: Duration) {
        let mut state = self.shared.lock();
        state.advanced = state.advanced.saturating_add(time);
        self.shared.changed.notify_all();
    }

    /// Makes all commands return an error, until [`recover`](Self::recover) is
    /// called.
    ///
    /// Clients can still connect: `HELLO`, `AUTH`, `SELECT` and `CLIENT` work as
    /// usual.
    ///
    /// ```
    /// # use fake_valkey::FakeValkey;
    /// # use redis::Commands;
    /// let server = FakeValkey::start();
    /// let mut connection = redis::Client::open(server.url())?.get_connection()?;
    ///
    /// server.fail_with("OOM command not allowed when used memory > 'maxmemory'.");
    /// assert!(connection.set::<_, _, ()>("key", "value").is_err());
    ///
    /// server.recover();
    /// assert!(connection.set::<_, _, ()>("key", "value").is_ok());
    /// # Ok::<(), redis::RedisError>(())
    /// ```
    pub fn fail_with(&self, error: impl Into<String>) {
        self.shared.lock().failure = Some(error.into());
    }

    /// Ends the effect of [`fail_with`](Self::fail_with).
    pub fn recover(&self) {
        self.shared.lock().failure = None;
    }

    /// Cuts all current connections. Clients can connect again.
    pub fn disconnect_clients(&self) {
        for client in self.shared.lock().clients.values() {
            // Fails if it is already closed.
            let _ = client.socket.shutdown(Shutdown::Both);
        }
    }
}

impl fmt::Debug for FakeValkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeValkey")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl Drop for FakeValkey {
    fn drop(&mut self) {
        self.shared.lock().stopped = true;
        self.shared.changed.notify_all();
        self.disconnect_clients();
        // Wakes up the thread that waits for connections.
        if TcpStream::connect(self.address).is_ok()
            && let Some(listener) = self.listener.take()
        {
            let _ = listener.join();
        }
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for (id, socket) in (1..).zip(listener.incoming()) {
        if shared.lock().stopped {
            return;
        }
        let Ok(socket) = socket else { continue };
        let shared = Arc::clone(shared);
        // Without a thread, the connection is closed.
        let _ = thread::Builder::new()
            .name(format!("fake-valkey client {id}"))
            .spawn(move || {
                // Fails when the client leaves, which is not a problem.
                let _ = serve(id, &socket, &shared);
                shared.lock().clients.remove(&id);
            });
    }
}

fn serve(id: i64, socket: &TcpStream, shared: &Shared) -> io::Result<()> {
    socket.set_nodelay(true)?;
    let (outbox, messages) = mpsc::channel::<Vec<u8>>();
    let mut output = socket.try_clone()?;
    let client = Client {
        socket: socket.try_clone()?,
        outbox,
        version: 2,
        channels: BTreeSet::default(),
        patterns: BTreeSet::default(),
    };
    {
        let mut state = shared.lock();
        if state.stopped {
            return Ok(());
        }
        state.clients.insert(id, client);
    }
    // Ends when the client is removed from the state.
    thread::Builder::new()
        .name(format!("fake-valkey output {id}"))
        .spawn(move || {
            while let Ok(bytes) = messages.recv() {
                if output.write_all(&bytes).is_err() {
                    return;
                }
            }
            let _ = output.shutdown(Shutdown::Both);
        })?;

    let mut input = BufReader::new(socket);
    let mut session = Session {
        id,
        ..Session::default()
    };
    while !session.closing {
        let command = match read_command(&mut input) {
            Ok(Some(command)) => command,
            Ok(None) => break,
            Err(error) => {
                if error.kind() == io::ErrorKind::InvalidData {
                    let reply = Reply::Error(format!("ERR Protocol error: {error}"));
                    if let Some(client) = shared.lock().clients.get(&id) {
                        client.send(&reply);
                    }
                }
                break;
            }
        };
        if !command.is_empty() {
            run(&command, &mut session, socket, shared)?;
        }
    }
    Ok(())
}

/// Runs a command, waits if it has to, and sends the reply.
fn run(
    command: &[Vec<u8>],
    session: &mut Session,
    socket: &TcpStream,
    shared: &Shared,
) -> io::Result<()> {
    let mut state = shared.lock();
    let started = state.now();
    let reply = loop {
        let reply = commands::run(&mut state, session, command);
        let Reply::Wait(seconds) = reply else {
            break reply;
        };
        #[allow(clippy::cast_possible_truncation)] // It is limited when it is read.
        let end = started.saturating_add((seconds * 1000.0).ceil() as i64);
        if state.stopped || (seconds > 0.0 && state.now() >= end) {
            break Reply::NilArray;
        }
        let pause = Duration::from_millis(20);
        let waited = shared.changed.wait_timeout(state, pause);
        drop(waited.unwrap_or_else(PoisonError::into_inner));
        // Otherwise, it would take an element that nobody receives.
        if has_left(socket)? {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        state = shared.lock();
    };
    if let Some(client) = state.clients.get(&session.id) {
        client.send(&reply);
    }
    drop(state);
    shared.changed.notify_all();
    Ok(())
}

fn has_left(socket: &TcpStream) -> io::Result<bool> {
    socket.set_read_timeout(Some(Duration::from_millis(1)))?;
    let left = match socket.peek(&mut [0]) {
        Ok(count) => count == 0,
        Err(error) => !matches!(
            error.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        ),
    };
    socket.set_read_timeout(None)?;
    Ok(left)
}
