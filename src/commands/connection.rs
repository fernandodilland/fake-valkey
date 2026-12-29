use super::{ANY, Context, Handler, Outcome, SYNTAX, database, option};
use crate::{
    number::parse_int,
    resp::Reply,
    state::{Bytes, Session},
};

pub(super) fn find(name: &str) -> Option<(Handler, usize, usize)> {
    Some(match name {
        "auth" => (|_, _| Ok(Reply::OK), 1, 2),
        "client" => (client, 1, ANY),
        "command" => (|_, _| Ok(Reply::Array(Vec::new())), 0, ANY),
        "echo" => (|_, a| Ok(Reply::bulk(&a[0])), 1, 1),
        "hello" => (hello, 0, ANY),
        "info" => (info, 0, ANY),
        "ping" => (ping, 0, 1),
        "quit" => (quit, 0, ANY),
        "reset" => (reset, 0, 0),
        "select" => (select, 1, 1),
        "time" => (time, 0, 0),
        _ => return None,
    })
}

/// The version of Valkey, and the one of Redis that it is compatible with.
const VERSION: &str = "9.0.0";
const REDIS_VERSION: &str = "7.2.4";

fn ping(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let client = context.state.clients.get(&context.session.id);
    if client.is_some_and(|client| client.version < 3 && client.subscriptions() > 0) {
        let message = arguments.first().map_or(&b""[..], |message| message);
        return Ok(Reply::array([b"pong", message]));
    }
    Ok(arguments.first().map_or(Reply::Status("PONG"), Reply::bulk))
}

fn hello(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let version = match arguments.first().map(|version| parse_int(version)) {
        None => None,
        Some(Some(2)) => Some(2),
        Some(Some(3)) => Some(3),
        Some(Some(_)) => return Err("NOPROTO unsupported protocol version".into()),
        Some(None) => {
            return Err("ERR Protocol version is not an integer or out of range".into());
        }
    };
    let mut options = arguments.get(1..).unwrap_or_default();
    while let [name, rest @ ..] = options {
        options = match (&*option(name), rest) {
            ("auth", [_, _, rest @ ..]) => rest,
            ("setname", [name, rest @ ..]) => {
                set_name(context, name)?;
                rest
            }
            (name, _) => return Err(format!("ERR Syntax error in HELLO option '{name}'")),
        };
    }
    let id = context.session.id;
    let mut current = 2;
    if let Some(client) = context.state.clients.get_mut(&id) {
        client.version = version.unwrap_or(client.version);
        current = client.version;
    }
    let pair = |name: &str, value| (Reply::bulk(name), value);
    Ok(Reply::Map(vec![
        pair("server", Reply::bulk("valkey")),
        pair("version", Reply::bulk(VERSION)),
        pair("proto", Reply::Int(current.into())),
        pair("id", Reply::Int(id)),
        pair("mode", Reply::bulk("standalone")),
        pair("role", Reply::bulk("master")),
        pair("modules", Reply::Array(Vec::new())),
    ]))
}

fn set_name(context: &mut Context, name: &[u8]) -> Result<(), String> {
    if !name.iter().all(u8::is_ascii_graphic) {
        return Err(
            "ERR Client names cannot contain spaces, newlines or special characters.".into(),
        );
    }
    context.session.name = name.to_vec();
    Ok(())
}

fn client(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    match (&*option(&arguments[0]), &arguments[1..]) {
        ("getname", []) if context.session.name.is_empty() => Ok(Reply::Nil),
        ("getname", []) => Ok(Reply::bulk(&context.session.name)),
        ("id", []) => Ok(Reply::Int(context.session.id)),
        ("setname", [name]) => set_name(context, name).map(|()| Reply::OK),
        ("setinfo", [_, _]) | ("no-evict" | "no-touch", [_]) => Ok(Reply::OK),
        (name, _) => Err(format!(
            "ERR 'client {name}' with these arguments is not available in fake-valkey"
        )),
    }
}

fn select(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    context.session.database = database(&arguments[0])?;
    Ok(Reply::OK)
}

fn quit(context: &mut Context, _: &[Bytes]) -> Outcome {
    context.session.closing = true;
    Ok(Reply::OK)
}

fn reset(context: &mut Context, _: &[Bytes]) -> Outcome {
    let id = context.session.id;
    *context.session = Session {
        id,
        ..Session::default()
    };
    if let Some(client) = context.state.clients.get_mut(&id) {
        client.version = 2;
        client.channels.clear();
        client.patterns.clear();
    }
    Ok(Reply::Status("RESET"))
}

fn time(context: &mut Context, _: &[Bytes]) -> Outcome {
    let time = context.state.time();
    Ok(Reply::array([
        time.as_secs().to_string(),
        time.subsec_micros().to_string(),
    ]))
}

fn info(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    if arguments.len() > 1 {
        return Err(SYNTAX.into());
    }
    let clients = context.state.clients.len();
    Ok(Reply::bulk(format!(
        "# Server\r\nredis_version:{REDIS_VERSION}\r\nserver_name:valkey\r\n\
         valkey_version:{VERSION}\r\nredis_mode:standalone\r\n\r\n\
         # Clients\r\nconnected_clients:{clients}\r\n\r\n\
         # Replication\r\nrole:master\r\nconnected_slaves:0\r\n"
    )))
}
