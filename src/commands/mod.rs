//! What each command does.
#![allow(clippy::unnecessary_wraps)] // All handlers have the same signature.
mod connection;
mod hashes;
mod keys;
mod lists;
mod pubsub;
mod sets;
mod sorted_sets;
mod strings;
mod transactions;

use crate::{
    number::{parse_double, parse_int},
    pattern,
    resp::Reply,
    state::{Bytes, DATABASES, Database, Session, State},
};

/// The reply or the message of the error.
type Outcome = Result<Reply, String>;
type Handler = fn(&mut Context, &[Bytes]) -> Outcome;

const ANY: usize = usize::MAX;
const SYNTAX: &str = "ERR syntax error";
const NOT_INTEGER: &str = "ERR value is not an integer or out of range";
const NOT_FLOAT: &str = "ERR value is not a valid float";
const NOT_POSITIVE: &str = "ERR value is out of range, must be positive";

/// Everything a command can work with.
struct Context<'a> {
    state: &'a mut State,
    session: &'a mut Session,
    /// The command, in lower case.
    name: &'a str,
    now: i64,
}

impl Context<'_> {
    fn db(&mut self) -> &mut Database {
        &mut self.state.databases[self.session.database]
    }

    fn wrong_arguments(&self) -> String {
        format!("ERR wrong number of arguments for '{}' command", self.name)
    }
}

/// The handler of a command, and how few and how many arguments it takes.
fn find(name: &str) -> Option<(Handler, usize, usize)> {
    [
        strings::find,
        hashes::find,
        lists::find,
        sets::find,
        sorted_sets::find,
        keys::find,
        transactions::find,
        pubsub::find,
        connection::find,
    ]
    .iter()
    .find_map(|find| find(name))
}

/// Runs a command, or keeps it for later in a transaction.
pub(crate) fn run(state: &mut State, session: &mut Session, command: &[Bytes]) -> Reply {
    let Some((name, arguments)) = command.split_first() else {
        return Reply::Several(Vec::new());
    };
    let name = String::from_utf8_lossy(name).to_lowercase();
    let handler = check(state, session, &name, arguments);
    if let Some(transaction) = &mut session.transaction {
        if handler.is_err() {
            transaction.broken = true;
        } else if !matches!(&*name, "exec" | "discard" | "quit" | "reset") {
            transaction.commands.push(command.to_vec());
            return Reply::Status("QUEUED");
        }
    }
    match handler {
        Ok(handler) => execute(state, session, &name, handler, arguments),
        Err(error) => Reply::Error(error),
    }
}

fn check(
    state: &State,
    session: &Session,
    name: &str,
    arguments: &[Bytes],
) -> Result<Handler, String> {
    let (handler, least, most) = find(name).ok_or_else(|| {
        format!("ERR unknown command '{name}': it is not available in fake-valkey")
    })?;
    if !(least..=most).contains(&arguments.len()) {
        return Err(format!(
            "ERR wrong number of arguments for '{name}' command"
        ));
    }
    let connecting = matches!(name, "hello" | "auth" | "select" | "client" | "quit");
    if let Some(error) = state.failure.as_ref().filter(|_| !connecting) {
        return Err(error.clone());
    }
    if session.transaction.is_some() && matches!(name, "multi" | "watch") {
        return Err(format!(
            "ERR Command '{name}' not allowed inside a transaction"
        ));
    }
    let client = state.clients.get(&session.id);
    let listening = client.is_some_and(|c| c.version < 3 && c.subscriptions() > 0);
    let allowed = name.ends_with("subscribe") || matches!(name, "ping" | "quit" | "reset");
    if listening && !allowed {
        let subcommand = arguments
            .first()
            .filter(|_| matches!(name, "client" | "pubsub"));
        let name = subcommand.map_or(name.into(), |sub| format!("{name}|{}", option(sub)));
        return Err(format!(
            "ERR Can't execute '{name}': only (P|S)SUBSCRIBE / (P|S)UNSUBSCRIBE / PING / QUIT / \
             RESET are allowed in this context"
        ));
    }
    Ok(handler)
}

fn execute(
    state: &mut State,
    session: &mut Session,
    name: &str,
    handler: Handler,
    arguments: &[Bytes],
) -> Reply {
    let now = state.now();
    state
        .databases
        .iter_mut()
        .for_each(|database| database.expire(now));
    let mut context = Context {
        state,
        session,
        name,
        now,
    };
    handler(&mut context, arguments).unwrap_or_else(Reply::Error)
}

fn int(argument: &[u8]) -> Result<i64, String> {
    parse_int(argument).ok_or_else(|| NOT_INTEGER.into())
}

/// The number of a database.
fn database(argument: &[u8]) -> Result<usize, String> {
    let number = i32::try_from(int(argument)?)
        .map_err(|_| "ERR value is out of range, value must between -2147483648 and 2147483647")?;
    let number = usize::try_from(number)
        .ok()
        .filter(|number| *number < DATABASES);
    number.ok_or_else(|| "ERR DB index is out of range".into())
}

fn double(argument: &[u8]) -> Result<f64, String> {
    parse_double(argument).ok_or_else(|| NOT_FLOAT.into())
}

/// A count that cannot be negative.
fn count(argument: &[u8]) -> Result<usize, String> {
    parse_int(argument)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| NOT_POSITIVE.into())
}

/// An option, in lower case.
fn option(argument: &[u8]) -> String {
    String::from_utf8_lossy(argument).to_ascii_lowercase()
}

/// Turns the first and the last position, which are negative when counted from
/// the end, into a range within `length`.
fn range(start: i64, stop: i64, length: usize) -> std::ops::Range<usize> {
    let size = i64::try_from(length).unwrap_or(i64::MAX);
    let place = |n: i64| if n < 0 { n.saturating_add(size) } else { n };
    let start = usize::try_from(place(start)).unwrap_or(0);
    let end = usize::try_from(place(stop).saturating_add(1))
        .unwrap_or(0)
        .min(length);
    start.min(end)..end
}

/// When something expires, in milliseconds since 1970, from an option such as
/// `EX` and its value.
fn deadline(context: &Context, unit: &str, value: &[u8]) -> Result<i64, String> {
    let number = int(value)?;
    let milliseconds = if unit.starts_with('p') {
        Some(number)
    } else {
        number.checked_mul(1000)
    };
    let start = if unit.ends_with("at") { 0 } else { context.now };
    milliseconds
        .and_then(|ms| ms.checked_add(start))
        .ok_or_else(|| format!("ERR invalid expire time in '{}' command", context.name))
}

/// The same, for commands that do not accept times that are not positive.
fn positive_deadline(context: &Context, unit: &str, value: &[u8]) -> Result<i64, String> {
    if int(value)? <= 0 {
        return Err(format!(
            "ERR invalid expire time in '{}' command",
            context.name
        ));
    }
    deadline(context, unit, value)
}

/// The options of `SCAN` and its relatives.
struct Scan {
    cursor: u64,
    count: usize,
    pattern: Option<Bytes>,
    kind: Option<String>,
    no_values: bool,
}

impl Scan {
    fn parse(cursor: &[u8], mut options: &[Bytes]) -> Result<Self, String> {
        let cursor = std::str::from_utf8(cursor)
            .ok()
            .and_then(|cursor| cursor.parse().ok());
        let cursor = cursor.ok_or("ERR invalid cursor")?;
        let mut scan = Self {
            cursor,
            count: 10,
            pattern: None,
            kind: None,
            no_values: false,
        };
        while let [name, rest @ ..] = options {
            options = match (&*option(name), rest) {
                ("novalues", rest) => {
                    scan.no_values = true;
                    rest
                }
                ("match", [pattern, rest @ ..]) => {
                    scan.pattern = Some(pattern.clone());
                    rest
                }
                ("count", [count, rest @ ..]) => {
                    scan.count = usize::try_from(int(count)?).unwrap_or(0);
                    if scan.count == 0 {
                        return Err(SYNTAX.into());
                    }
                    rest
                }
                ("type", [kind, rest @ ..]) => {
                    scan.kind = Some(option(kind));
                    rest
                }
                _ => return Err(SYNTAX.into()),
            };
        }
        Ok(scan)
    }

    /// Selects the elements of a page, and returns the cursor for the next one.
    ///
    /// Elements are visited in the order of their hashes, and the cursor is the
    /// hash to continue with. So whatever is there from the beginning to the end
    /// is returned, no matter what is added or removed in between.
    fn page<'a, T>(
        &self,
        elements: impl ExactSizeIterator<Item = (&'a Bytes, T)>,
        small: usize,
    ) -> (Reply, Vec<(&'a Bytes, T)>) {
        let count = if elements.len() <= small {
            usize::MAX
        } else {
            self.count
        };
        let mut elements: Vec<_> = elements
            .map(|element| (hash(element.0), element))
            .filter(|e| e.0 >= self.cursor)
            .collect();
        elements.sort_by_key(|(hash, _)| *hash);
        let next = elements.get(count).map(|(hash, _)| *hash);
        let page = elements
            .into_iter()
            .take_while(|(hash, _)| next.is_none_or(|next| *hash < next))
            .map(|(_, element)| element)
            .filter(|(name, _)| {
                self.pattern
                    .as_ref()
                    .is_none_or(|p| pattern::matches(p, name))
            })
            .collect();
        (Reply::bulk(next.unwrap_or(0).to_string()), page)
    }
}

/// FNV-1a, limited to what every client can read as a cursor. Never zero, which
/// stands for the beginning and the end.
fn hash(bytes: &[u8]) -> u64 {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    (hash >> 16) + 1
}

#[cfg(test)]
mod tests {
    use super::find;

    #[test]
    fn documented_commands_exist() {
        let documentation = include_str!("../lib.rs");
        let list = documentation.split("# Commands").nth(1).unwrap();
        let list = list.split("Streams, scripts").next().unwrap();
        let commands: Vec<_> = list
            .split('`')
            .skip(1)
            .step_by(2)
            .filter(|name| !["CHANNELS", "NUMPAT", "NUMSUB"].contains(name))
            // The subcommands of `CLIENT`.
            .filter(|name| !["GETNAME", "ID", "SETINFO", "SETNAME"].contains(name))
            .filter(|name| !name.starts_with("NO-"))
            .collect();
        assert!(commands.len() > 120, "{}", commands.len());
        for name in commands {
            assert!(find(&name.to_lowercase()).is_some(), "{name}");
        }
    }
}
