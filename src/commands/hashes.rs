use super::{ANY, Context, Handler, NOT_FLOAT, Outcome, SYNTAX, Scan, double, int};
use crate::{
    number::{add_decimal, parse_double, parse_int},
    resp::Reply,
    state::{Bytes, Hash},
};

pub(super) fn find(name: &str) -> Option<(Handler, usize, usize)> {
    Some(match name {
        "hdel" => (hdel, 2, ANY),
        "hexists" => (hexists, 2, 2),
        "hget" => (hget, 2, 2),
        "hgetall" => (hgetall, 1, 1),
        "hincrby" => (hincrby, 3, 3),
        "hincrbyfloat" => (hincrbyfloat, 3, 3),
        "hkeys" => (hkeys, 1, 1),
        "hlen" => (hlen, 1, 1),
        "hmget" => (hmget, 2, ANY),
        "hmset" => (hmset, 3, ANY),
        "hscan" => (hscan, 2, ANY),
        "hset" => (hset, 3, ANY),
        "hsetnx" => (hsetnx, 3, 3),
        "hstrlen" => (hstrlen, 2, 2),
        "hvals" => (hvals, 1, 1),
        _ => return None,
    })
}

/// A field of a hash, if both exist.
fn field<'a>(context: &'a mut Context, arguments: &[Bytes]) -> Result<Option<&'a Bytes>, String> {
    Ok(context
        .db()
        .get::<Hash>(&arguments[0])?
        .and_then(|hash| hash.get(&arguments[1])))
}

fn put(context: &mut Context, key: &[u8], field: &[u8], value: &[u8]) -> Result<bool, String> {
    let hash = context.db().get_or_create::<Hash>(key)?;
    let new = hash.insert(field.to_vec(), value.to_vec()).is_none();
    context.db().changed(key);
    Ok(new)
}

fn hset(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (pairs, []) = arguments[1..].as_chunks::<2>() else {
        return Err(context.wrong_arguments());
    };
    let mut new = 0;
    for [field, value] in pairs {
        new += i64::from(put(context, &arguments[0], field, value)?);
    }
    Ok(Reply::Int(new))
}

fn hmset(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    hset(context, arguments).map(|_| Reply::OK)
}

fn hsetnx(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let missing = field(context, arguments)?.is_none();
    if missing {
        put(context, &arguments[0], &arguments[1], &arguments[2])?;
    }
    Ok(Reply::Int(missing.into()))
}

fn hget(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::maybe(field(context, arguments)?))
}

fn hexists(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::Int(field(context, arguments)?.is_some().into()))
}

fn hstrlen(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::len(field(context, arguments)?.map_or(0, Vec::len)))
}

fn hmget(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let hash = context.db().get::<Hash>(&arguments[0])?;
    let get = |field| Reply::maybe(hash.and_then(|hash| hash.get(field)));
    Ok(Reply::Array(arguments[1..].iter().map(get).collect()))
}

fn hgetall(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let hash = context.db().get::<Hash>(&arguments[0])?;
    let pairs = hash
        .into_iter()
        .flatten()
        .map(|(f, v)| (Reply::bulk(f), Reply::bulk(v)));
    Ok(Reply::Map(pairs.collect()))
}

fn hkeys(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let hash = context.db().get::<Hash>(&arguments[0])?;
    Ok(Reply::array(hash.into_iter().flat_map(Hash::keys)))
}

fn hvals(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let hash = context.db().get::<Hash>(&arguments[0])?;
    Ok(Reply::array(hash.into_iter().flat_map(Hash::values)))
}

fn hlen(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::len(
        context
            .db()
            .get::<Hash>(&arguments[0])?
            .map_or(0, Hash::len),
    ))
}

fn hdel(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let Some(hash) = context.db().get_mut::<Hash>(&arguments[0])? else {
        return Ok(Reply::Int(0));
    };
    let removed = arguments[1..]
        .iter()
        .filter(|field| hash.remove(*field).is_some())
        .count();
    if removed > 0 {
        context.db().changed(&arguments[0]);
    }
    Ok(Reply::len(removed))
}

fn hincrby(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let number = int(&arguments[2])?;
    let current = field(context, arguments)?.map_or(Some(0), |value| parse_int(value));
    let current = current.ok_or("ERR hash value is not an integer")?;
    let sum = current
        .checked_add(number)
        .ok_or("ERR increment or decrement would overflow")?;
    put(
        context,
        &arguments[0],
        &arguments[1],
        sum.to_string().as_bytes(),
    )?;
    Ok(Reply::Int(sum))
}

fn hincrbyfloat(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    if double(&arguments[2])?.is_infinite() {
        return Err("ERR value is NaN or Infinity".into());
    }
    let current = field(context, arguments)?
        .cloned()
        .unwrap_or_else(|| b"0".to_vec());
    parse_double(&current).ok_or("ERR hash value is not a float")?;
    let text = |bytes| std::str::from_utf8(bytes).map_err(|_| NOT_FLOAT);
    let sum = add_decimal(text(&current)?, text(&arguments[2])?)
        .ok_or("ERR increment would produce NaN or Infinity")?;
    put(context, &arguments[0], &arguments[1], sum.as_bytes())?;
    Ok(Reply::bulk(sum))
}

fn hscan(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let scan = Scan::parse(&arguments[1], &arguments[2..])?;
    if scan.kind.is_some() {
        return Err(SYNTAX.into());
    }
    let empty = Hash::new();
    let hash = context.db().get::<Hash>(&arguments[0])?.unwrap_or(&empty);
    let (next, page) = scan.page(hash.iter(), 128);
    let mut items = Vec::new();
    for (field, value) in page {
        items.push(Reply::bulk(field));
        if !scan.no_values {
            items.push(Reply::bulk(value));
        }
    }
    Ok(Reply::Array(vec![next, Reply::Array(items)]))
}
