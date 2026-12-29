use super::{
    ANY, Context, Handler, Outcome, SYNTAX, Scan, database as parse_database, deadline, option,
};
use crate::{pattern, resp::Reply, state::Bytes};

pub(super) fn find(name: &str) -> Option<(Handler, usize, usize)> {
    Some(match name {
        "copy" => (copy, 2, ANY),
        "dbsize" => (|c, _| Ok(Reply::len(c.db().keys().len())), 0, 0),
        "del" | "unlink" => (del, 1, ANY),
        "exists" | "touch" => (exists, 1, ANY),
        "expire" => (|c, a| expire(c, a, "ex"), 2, ANY),
        "expireat" => (|c, a| expire(c, a, "exat"), 2, ANY),
        "expiretime" => (|c, a| Ok(remaining(c, a, 0, 1000)), 1, 1),
        "flushall" => (flushall, 0, 1),
        "flushdb" => (flushdb, 0, 1),
        "keys" => (keys, 1, 1),
        "persist" => (persist, 1, 1),
        "pexpire" => (|c, a| expire(c, a, "px"), 2, ANY),
        "pexpireat" => (|c, a| expire(c, a, "pxat"), 2, ANY),
        "pexpiretime" => (|c, a| Ok(remaining(c, a, 0, 1)), 1, 1),
        "pttl" => (|c, a| Ok(remaining(c, a, c.now, 1)), 1, 1),
        "randomkey" => (randomkey, 0, 0),
        "rename" => (rename, 2, 2),
        "renamenx" => (renamenx, 2, 2),
        "scan" => (scan, 1, ANY),
        "ttl" => (|c, a| Ok(remaining(c, a, c.now, 1000)), 1, 1),
        "type" => (type_name, 1, 1),
        _ => return None,
    })
}

fn del(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::len(
        arguments
            .iter()
            .filter(|key| context.db().remove(key).is_some())
            .count(),
    ))
}

fn exists(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::len(
        arguments
            .iter()
            .filter(|key| context.db().entry(key).is_some())
            .count(),
    ))
}

fn type_name(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let entry = context.db().entry(&arguments[0]);
    Ok(Reply::Status(
        entry.map_or("none", |entry| entry.value.type_name()),
    ))
}

fn expire(context: &mut Context, arguments: &[Bytes], unit: &str) -> Outcome {
    let (mut nx, mut xx, mut gt, mut lt) = (false, false, false, false);
    let when = deadline(context, unit, &arguments[1]);
    for argument in &arguments[2..] {
        match &*option(argument) {
            "nx" => nx = true,
            "xx" => xx = true,
            "gt" => gt = true,
            "lt" => lt = true,
            _ => {
                let name = String::from_utf8_lossy(argument);
                return Err(format!("ERR Unsupported option {name}"));
            }
        }
    }
    if nx && (xx || gt || lt) {
        return Err("ERR NX and XX, GT or LT options at the same time are not compatible".into());
    }
    if gt && lt {
        return Err("ERR GT and LT options at the same time are not compatible".into());
    }
    let when = when?;
    let Some(entry) = context.db().entry(&arguments[0]) else {
        return Ok(Reply::Int(0));
    };
    // Without an expiry, a key lives longer than any other.
    let current = entry.expires.unwrap_or(i64::MAX);
    let refused = nx && entry.expires.is_some()
        || xx && entry.expires.is_none()
        || gt && when <= current
        || lt && when >= current;
    if refused {
        return Ok(Reply::Int(0));
    }
    if when <= context.now {
        context.db().remove(&arguments[0]);
    } else {
        context.db().set_expiry(&arguments[0], Some(when));
    }
    Ok(Reply::Int(1))
}

/// The time from `start` until the key expires, in units of some milliseconds.
fn remaining(context: &mut Context, arguments: &[Bytes], start: i64, unit: i64) -> Reply {
    Reply::Int(
        match context.db().entry(&arguments[0]).map(|entry| entry.expires) {
            None => -2,
            Some(None) => -1,
            Some(Some(expires)) => (expires - start + unit / 2) / unit,
        },
    )
}

fn persist(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let entry = context.db().entry(&arguments[0]);
    let expires = entry.is_some_and(|entry| entry.expires.is_some());
    if expires {
        context.db().set_expiry(&arguments[0], None);
    }
    Ok(Reply::Int(expires.into()))
}

fn check_flush(arguments: &[Bytes]) -> Result<(), String> {
    match arguments {
        [mode] if !["async", "sync"].contains(&&*option(mode)) => Err(SYNTAX.into()),
        _ => Ok(()),
    }
}

fn flushdb(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    check_flush(arguments)?;
    context.db().clear();
    Ok(Reply::OK)
}

fn flushall(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    check_flush(arguments)?;
    for database in &mut context.state.databases {
        database.clear();
    }
    Ok(Reply::OK)
}

fn keys(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::array(
        context
            .db()
            .keys()
            .filter(|key| pattern::matches(&arguments[0], key)),
    ))
}

fn scan(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let scan = Scan::parse(&arguments[0], &arguments[1..])?;
    if scan.no_values {
        return Err(SYNTAX.into());
    }
    if let Some(kind) = &scan.kind
        && !["string", "list", "set", "zset", "hash", "stream"].contains(&kind.as_str())
    {
        return Err(format!("ERR unknown type name '{kind}'"));
    }
    let db = context.db();
    let (next, mut page) = scan.page(db.keys().map(|key| (key, ())), 0);
    if let Some(kind) = &scan.kind {
        page.retain(|(key, ())| db.entry(key).is_some_and(|e| e.value.type_name() == kind));
    }
    Ok(Reply::Array(vec![
        next,
        Reply::array(page.into_iter().map(|(key, ())| key)),
    ]))
}

fn randomkey(context: &mut Context, _: &[Bytes]) -> Outcome {
    let keys = context.db().keys().len();
    if keys == 0 {
        return Ok(Reply::Nil);
    }
    let place = context.state.random(keys);
    Ok(Reply::maybe(context.db().keys().nth(place)))
}

fn rename(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    if arguments[0] == arguments[1] && context.db().entry(&arguments[0]).is_some() {
        return Ok(Reply::OK);
    }
    let entry = context
        .db()
        .remove(&arguments[0])
        .ok_or("ERR no such key")?;
    context.db().insert(&arguments[1], entry);
    Ok(Reply::OK)
}

fn renamenx(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    context.db().entry(&arguments[0]).ok_or("ERR no such key")?;
    if context.db().entry(&arguments[1]).is_some() {
        return Ok(Reply::Int(0));
    }
    rename(context, arguments)?;
    Ok(Reply::Int(1))
}

fn copy(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let [source, destination, options @ ..] = arguments else {
        return Err(SYNTAX.into());
    };
    let (mut database, mut replace, mut options) = (context.session.database, false, options);
    while let [name, rest @ ..] = options {
        options = match (&*option(name), rest) {
            ("replace", rest) => {
                replace = true;
                rest
            }
            ("db", [number, rest @ ..]) => {
                database = parse_database(number)?;
                rest
            }
            _ => return Err(SYNTAX.into()),
        };
    }
    if database == context.session.database && source == destination {
        return Err("ERR source and destination objects are the same".into());
    }
    let Some(entry) = context.db().entry(source).cloned() else {
        return Ok(Reply::Int(0));
    };
    let target = &mut context.state.databases[database];
    if target.entry(destination).is_some() && !replace {
        return Ok(Reply::Int(0));
    }
    target.insert(destination, entry);
    Ok(Reply::Int(1))
}
