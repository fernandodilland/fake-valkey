use super::{ANY, Context, Handler, Outcome, option};
use crate::{
    pattern,
    resp::Reply,
    state::{Bytes, Client},
};
use std::collections::BTreeSet;

pub(super) fn find(name: &str) -> Option<(Handler, usize, usize)> {
    Some(match name {
        "psubscribe" => (|c, a| Ok(subscribe(c, a, "psubscribe", patterns)), 1, ANY),
        "publish" => (publish, 2, 2),
        "pubsub" => (pubsub, 1, ANY),
        "punsubscribe" => (
            |c, a| Ok(unsubscribe(c, a, "punsubscribe", patterns)),
            0,
            ANY,
        ),
        "subscribe" => (|c, a| Ok(subscribe(c, a, "subscribe", channels)), 1, ANY),
        "unsubscribe" => (
            |c, a| Ok(unsubscribe(c, a, "unsubscribe", channels)),
            0,
            ANY,
        ),
        _ => return None,
    })
}

type Select = fn(&mut Client) -> &mut BTreeSet<Bytes>;

fn channels(client: &mut Client) -> &mut BTreeSet<Bytes> {
    &mut client.channels
}

fn patterns(client: &mut Client) -> &mut BTreeSet<Bytes> {
    &mut client.patterns
}

/// Tells the client how many subscriptions it has now.
fn confirm(client: &Client, action: &str, name: Reply) -> Reply {
    Reply::Push(vec![
        Reply::bulk(action),
        name,
        Reply::len(client.subscriptions()),
    ])
}

fn subscribe(context: &mut Context, names: &[Bytes], action: &str, select: Select) -> Reply {
    let Some(client) = context.state.clients.get_mut(&context.session.id) else {
        return Reply::Several(Vec::new());
    };
    let subscribe = |name: &Bytes| {
        select(client).insert(name.clone());
        confirm(client, action, Reply::bulk(name))
    };
    Reply::Several(names.iter().map(subscribe).collect())
}

/// Without names, it ends all subscriptions of its kind.
fn unsubscribe(context: &mut Context, names: &[Bytes], action: &str, select: Select) -> Reply {
    let Some(client) = context.state.clients.get_mut(&context.session.id) else {
        return Reply::Several(Vec::new());
    };
    let all: Vec<_> = select(client).iter().cloned().collect();
    let names = if names.is_empty() { &all } else { names };
    if names.is_empty() {
        return confirm(client, action, Reply::Nil);
    }
    let unsubscribe = |name: &Bytes| {
        select(client).remove(name);
        confirm(client, action, Reply::bulk(name))
    };
    Reply::Several(names.iter().map(unsubscribe).collect())
}

fn publish(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let [channel, message] = arguments else {
        return Err(context.wrong_arguments());
    };
    let mut receivers = 0;
    for client in context.state.clients.values() {
        if client.channels.contains(channel) {
            let message = [&b"message"[..], channel, message].map(Reply::bulk);
            client.send(&Reply::Push(message.into()));
            receivers += 1;
        }
        for pattern in client
            .patterns
            .iter()
            .filter(|p| pattern::matches(p, channel))
        {
            let message = [&b"pmessage"[..], pattern, channel, message].map(Reply::bulk);
            client.send(&Reply::Push(message.into()));
            receivers += 1;
        }
    }
    Ok(Reply::Int(receivers))
}

fn pubsub(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let clients = || context.state.clients.values();
    match (&*option(&arguments[0]), &arguments[1..]) {
        ("channels", filter @ ([] | [_])) => {
            let channels: BTreeSet<_> = clients().flat_map(|client| &client.channels).collect();
            let matches = |name: &&Bytes| filter.iter().all(|p| pattern::matches(p, name));
            Ok(Reply::array(channels.into_iter().filter(matches)))
        }
        ("numsub", names) => {
            let pair = |name: &Bytes| {
                let count = clients()
                    .filter(|client| client.channels.contains(name))
                    .count();
                [Reply::bulk(name), Reply::len(count)]
            };
            Ok(Reply::Array(names.iter().flat_map(pair).collect()))
        }
        ("numpat", []) => {
            let patterns: BTreeSet<_> = clients().flat_map(|client| &client.patterns).collect();
            Ok(Reply::len(patterns.len()))
        }
        (name, _) => Err(format!(
            "ERR 'pubsub {name}' is not available in fake-valkey"
        )),
    }
}
