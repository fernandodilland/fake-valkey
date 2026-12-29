use super::{ANY, Context, Handler, NOT_INTEGER, Outcome, SYNTAX, Scan, count, option};
use crate::{
    number::parse_int,
    resp::Reply,
    state::{Bytes, Entry, Set, Value},
};

pub(super) fn find(name: &str) -> Option<(Handler, usize, usize)> {
    Some(match name {
        "sadd" => (sadd, 2, ANY),
        "scard" => (scard, 1, 1),
        "sdiff" => (|c, a| combine(c, a, sdiff), 1, ANY),
        "sdiffstore" => (|c, a| store(c, a, sdiff), 2, ANY),
        "sinter" => (|c, a| combine(c, a, sinter), 1, ANY),
        "sintercard" => (sintercard, 2, ANY),
        "sinterstore" => (|c, a| store(c, a, sinter), 2, ANY),
        "sismember" => (sismember, 2, 2),
        "smembers" => (smembers, 1, 1),
        "smismember" => (smismember, 2, ANY),
        "smove" => (smove, 3, 3),
        "spop" => (spop, 1, 2),
        "srandmember" => (srandmember, 1, 2),
        "srem" => (srem, 2, ANY),
        "sscan" => (sscan, 2, ANY),
        "sunion" => (|c, a| combine(c, a, sunion), 1, ANY),
        "sunionstore" => (|c, a| store(c, a, sunion), 2, ANY),
        _ => return None,
    })
}

type Combine = fn(Vec<Set>) -> Set;

fn sinter(sets: Vec<Set>) -> Set {
    sets.into_iter().reduce(|a, b| &a & &b).unwrap_or_default()
}

fn sunion(sets: Vec<Set>) -> Set {
    sets.into_iter().flatten().collect()
}

fn sdiff(sets: Vec<Set>) -> Set {
    sets.into_iter().reduce(|a, b| &a - &b).unwrap_or_default()
}

fn read(context: &mut Context, keys: &[Bytes]) -> Result<Vec<Set>, String> {
    let read = |key: &Bytes| Ok(context.db().get::<Set>(key)?.cloned().unwrap_or_default());
    keys.iter().map(read).collect()
}

fn combine(context: &mut Context, arguments: &[Bytes], combine: Combine) -> Outcome {
    Ok(Reply::set(combine(read(context, arguments)?)))
}

fn store(context: &mut Context, arguments: &[Bytes], combine: Combine) -> Outcome {
    let set = combine(read(context, &arguments[1..])?);
    let length = set.len();
    if set.is_empty() {
        context.db().remove(&arguments[0]);
    } else {
        context.db().insert(
            &arguments[0],
            Entry {
                value: Value::Set(set),
                expires: None,
            },
        );
    }
    Ok(Reply::len(length))
}

fn sintercard(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let keys = parse_int(&arguments[0])
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n > 0);
    let keys = keys.ok_or("ERR numkeys should be greater than 0")?;
    let (keys, options) = arguments[1..]
        .split_at_checked(keys)
        .ok_or("ERR Number of keys can't be greater than number of args")?;
    let (options, []) = options.as_chunks::<2>() else {
        return Err(SYNTAX.into());
    };
    let mut limit = 0;
    for [name, value] in options {
        if option(name) != "limit" {
            return Err(SYNTAX.into());
        }
        limit = count(value).map_err(|_| "ERR LIMIT can't be negative")?;
    }
    let length = sinter(read(context, keys)?).len();
    Ok(Reply::len(if limit == 0 {
        length
    } else {
        length.min(limit)
    }))
}

fn sadd(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let set = context.db().get_or_create::<Set>(&arguments[0])?;
    let added = arguments[1..]
        .iter()
        .filter(|member| set.insert((*member).clone()))
        .count();
    if added > 0 {
        context.db().changed(&arguments[0]);
    }
    Ok(Reply::len(added))
}

fn srem(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let Some(set) = context.db().get_mut::<Set>(&arguments[0])? else {
        return Ok(Reply::Int(0));
    };
    let removed = arguments[1..]
        .iter()
        .filter(|member| set.remove(*member))
        .count();
    if removed > 0 {
        context.db().changed(&arguments[0]);
    }
    Ok(Reply::len(removed))
}

fn scard(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::len(
        context.db().get::<Set>(&arguments[0])?.map_or(0, Set::len),
    ))
}

fn smembers(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::set(
        context
            .db()
            .get::<Set>(&arguments[0])?
            .into_iter()
            .flatten(),
    ))
}

fn sismember(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let set = context.db().get::<Set>(&arguments[0])?;
    Ok(Reply::Int(
        set.is_some_and(|set| set.contains(&arguments[1])).into(),
    ))
}

fn smismember(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let set = context.db().get::<Set>(&arguments[0])?;
    let contains = |member| Reply::Int(set.is_some_and(|set| set.contains(member)).into());
    Ok(Reply::Array(arguments[1..].iter().map(contains).collect()))
}

fn smove(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let [source, destination, member] = arguments else {
        return Err(SYNTAX.into());
    };
    let Some(set) = context.db().get::<Set>(source)? else {
        return Ok(Reply::Int(0));
    };
    let found = set.contains(member);
    context.db().get::<Set>(destination)?;
    if found && source != destination {
        if let Some(set) = context.db().get_mut::<Set>(source)? {
            set.remove(member);
        }
        context.db().changed(source);
        context
            .db()
            .get_or_create::<Set>(destination)?
            .insert(member.clone());
        context.db().changed(destination);
    }
    Ok(Reply::Int(found.into()))
}

/// Chooses different members at random.
fn choose(context: &mut Context, mut members: Vec<Bytes>, count: usize) -> Vec<Bytes> {
    let count = count.min(members.len());
    for i in 0..count {
        let other = i + context.state.random(members.len() - i);
        members.swap(i, other);
    }
    members.truncate(count);
    members
}

fn members(context: &mut Context, key: &[u8]) -> Result<Vec<Bytes>, String> {
    Ok(context
        .db()
        .get::<Set>(key)?
        .into_iter()
        .flatten()
        .cloned()
        .collect())
}

fn spop(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let limit = arguments
        .get(1)
        .map(|argument| count(argument))
        .transpose()?;
    let members = members(context, &arguments[0])?;
    let taken = choose(context, members, limit.unwrap_or(1));
    if let Some(set) = context
        .db()
        .get_mut::<Set>(&arguments[0])?
        .filter(|_| !taken.is_empty())
    {
        set.retain(|member| !taken.contains(member));
        context.db().changed(&arguments[0]);
    }
    Ok(if limit.is_some() {
        Reply::set(taken)
    } else {
        Reply::maybe(taken.first())
    })
}

fn srandmember(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let limit = arguments.get(1).map(|argument| {
        parse_int(argument)
            .filter(|n| n.unsigned_abs() < 1 << 62)
            .ok_or(NOT_INTEGER)
    });
    let limit = limit.transpose()?;
    let members = members(context, &arguments[0])?;
    let Some(limit) = limit else {
        return Ok(Reply::maybe(choose(context, members, 1).first()));
    };
    let count = usize::try_from(limit.unsigned_abs()).unwrap_or(usize::MAX);
    if limit >= 0 {
        return Ok(Reply::array(choose(context, members, count)));
    }
    // A negative count allows repeated members.
    let count = if members.is_empty() { 0 } else { count };
    Ok(Reply::array(
        (0..count).map(|_| &members[context.state.random(members.len())]),
    ))
}

fn sscan(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let scan = Scan::parse(&arguments[1], &arguments[2..])?;
    if scan.kind.is_some() || scan.no_values {
        return Err(SYNTAX.into());
    }
    let empty = Set::new();
    let set = context.db().get::<Set>(&arguments[0])?.unwrap_or(&empty);
    let (next, page) = scan.page(set.iter().map(|member| (member, ())), 128);
    Ok(Reply::Array(vec![
        next,
        Reply::array(page.into_iter().map(|(member, ())| member)),
    ]))
}
