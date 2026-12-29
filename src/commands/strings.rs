use super::{
    ANY, Context, Handler, NOT_FLOAT, NOT_INTEGER, Outcome, SYNTAX, double, int, option,
    positive_deadline, range,
};
use crate::{
    number::{add_decimal, parse_int},
    resp::{MAX_BULK, Reply},
    state::{Bytes, Entry, Value},
};
use std::ops::Range;

pub(super) fn find(name: &str) -> Option<(Handler, usize, usize)> {
    Some(match name {
        "append" => (append, 2, 2),
        "bitcount" => (bitcount, 1, 4),
        "decr" => (|c, a| add(c, &a[0], -1), 1, 1),
        "decrby" => (decrby, 2, 2),
        "delifeq" => (delifeq, 2, 2),
        "get" => (get, 1, 1),
        "getbit" => (getbit, 2, 2),
        "getdel" => (getdel, 1, 1),
        "getex" => (getex, 1, ANY),
        "getrange" => (getrange, 3, 3),
        "getset" => (getset, 2, 2),
        "incr" => (|c, a| add(c, &a[0], 1), 1, 1),
        "incrby" => (|c, a| int(&a[1]).and_then(|n| add(c, &a[0], n)), 2, 2),
        "incrbyfloat" => (incrbyfloat, 2, 2),
        "mget" => (mget, 1, ANY),
        "mset" => (mset, 2, ANY),
        "msetnx" => (msetnx, 2, ANY),
        "psetex" => (|c, a| setex(c, a, "px"), 3, 3),
        "set" => (set, 2, ANY),
        "setbit" => (setbit, 3, 3),
        "setex" => (|c, a| setex(c, a, "ex"), 3, 3),
        "setnx" => (setnx, 2, 2),
        "setrange" => (setrange, 3, 3),
        "strlen" => (strlen, 1, 1),
        _ => return None,
    })
}

const TOO_LONG: &str = "ERR string exceeds maximum allowed size (proto-max-bulk-len)";

/// Replaces a key, including its expiry.
fn put(context: &mut Context, key: &[u8], value: &[u8], expires: Option<i64>) {
    context.db().insert(
        key,
        Entry {
            value: Value::String(value.to_vec()),
            expires,
        },
    );
}

fn get(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::maybe(context.db().get::<Bytes>(&arguments[0])?))
}

fn set(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let [key, value, options @ ..] = arguments else {
        return Err(SYNTAX.into());
    };
    let (mut condition, mut expiry, mut keep, mut old) = (None, None, false, false);
    let mut options = options;
    while let [name, rest @ ..] = options {
        let name = option(name);
        options = match (&*name, rest) {
            ("get", rest) => {
                old = true;
                rest
            }
            ("nx" | "xx", rest)
                if condition
                    .as_ref()
                    .is_none_or(|c| *c == (name.clone(), None)) =>
            {
                condition = Some((name, None));
                rest
            }
            ("ifeq", [expected, rest @ ..]) if condition.is_none() => {
                condition = Some((name, Some(expected)));
                rest
            }
            ("keepttl", rest) if expiry.is_none() => {
                keep = true;
                rest
            }
            ("ex" | "px" | "exat" | "pxat", [time, rest @ ..]) if expiry.is_none() && !keep => {
                expiry = Some((name, time));
                rest
            }
            _ => return Err(SYNTAX.into()),
        };
    }
    let expiry = expiry
        .map(|(unit, time)| positive_deadline(context, &unit, time))
        .transpose()?;

    let equal = matches!(&condition, Some((name, _)) if name == "ifeq");
    let current = if old || equal {
        context.db().get::<Bytes>(key)?.cloned()
    } else {
        None
    };
    let exists = context.db().entry(key).is_some();
    let allowed = match &condition {
        None => true,
        Some((_, Some(expected))) => current.as_ref() == Some(*expected),
        Some((name, None)) => (name == "xx") == exists,
    };
    if allowed {
        let kept = context
            .db()
            .entry(key)
            .and_then(|entry| entry.expires)
            .filter(|_| keep);
        put(context, key, value, expiry.or(kept));
    }
    Ok(match (old, allowed) {
        (true, _) => Reply::maybe(current),
        (false, true) => Reply::OK,
        (false, false) => Reply::Nil,
    })
}

fn setex(context: &mut Context, arguments: &[Bytes], unit: &str) -> Outcome {
    let expires = positive_deadline(context, unit, &arguments[1])?;
    put(context, &arguments[0], &arguments[2], Some(expires));
    Ok(Reply::OK)
}

fn setnx(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let missing = context.db().entry(&arguments[0]).is_none();
    if missing {
        put(context, &arguments[0], &arguments[1], None);
    }
    Ok(Reply::Int(missing.into()))
}

fn getset(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let old = get(context, arguments)?;
    put(context, &arguments[0], &arguments[1], None);
    Ok(old)
}

fn getdel(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let old = get(context, arguments)?;
    context.db().remove(&arguments[0]);
    Ok(old)
}

fn delifeq(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let equal = context.db().get::<Bytes>(&arguments[0])? == Some(&arguments[1]);
    if equal {
        context.db().remove(&arguments[0]);
    }
    Ok(Reply::Int(equal.into()))
}

fn getex(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let expiry = match &arguments[1..] {
        [] => None,
        [name] if option(name) == "persist" => Some(None),
        [name, time] if ["ex", "px", "exat", "pxat"].contains(&&*option(name)) => {
            Some(Some((option(name), time)))
        }
        _ => return Err(SYNTAX.into()),
    };
    let value = get(context, arguments)?;
    if let Some(expiry) = expiry.filter(|_| value != Reply::Nil) {
        let expiry = expiry.map(|(unit, time)| positive_deadline(context, &unit, time));
        let expiry = expiry.transpose()?;
        let current = context
            .db()
            .entry(&arguments[0])
            .and_then(|entry| entry.expires);
        if expiry.is_some() || current.is_some() {
            context.db().set_expiry(&arguments[0], expiry);
        }
    }
    Ok(value)
}

fn mget(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let get = |key: &Bytes| Reply::maybe(context.db().get::<Bytes>(key).ok().flatten());
    Ok(Reply::Array(arguments.iter().map(get).collect()))
}

fn mset(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (pairs, []) = arguments.as_chunks::<2>() else {
        return Err(context.wrong_arguments());
    };
    for [key, value] in pairs {
        put(context, key, value, None);
    }
    Ok(Reply::OK)
}

fn msetnx(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (pairs, []) = arguments.as_chunks::<2>() else {
        return Err(context.wrong_arguments());
    };
    if pairs
        .iter()
        .any(|[key, _]| context.db().entry(key).is_some())
    {
        return Ok(Reply::Int(0));
    }
    mset(context, arguments)?;
    Ok(Reply::Int(1))
}

fn add(context: &mut Context, key: &[u8], number: i64) -> Outcome {
    let current = context.db().get::<Bytes>(key)?;
    let current = current
        .map_or(Some(0), |value| parse_int(value))
        .ok_or(NOT_INTEGER)?;
    let sum = current
        .checked_add(number)
        .ok_or("ERR increment or decrement would overflow")?;
    *context.db().get_or_create::<Bytes>(key)? = sum.to_string().into_bytes();
    context.db().changed(key);
    Ok(Reply::Int(sum))
}

fn decrby(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let number = int(&arguments[1])?
        .checked_neg()
        .ok_or("ERR decrement would overflow")?;
    add(context, &arguments[0], number)
}

fn incrbyfloat(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let [key, number] = arguments else {
        return Err(SYNTAX.into());
    };
    let current = context
        .db()
        .get::<Bytes>(key)?
        .cloned()
        .unwrap_or_else(|| b"0".to_vec());
    double(&current)?;
    double(number)?;
    let text = |bytes| std::str::from_utf8(bytes).map_err(|_| NOT_FLOAT);
    let sum = add_decimal(text(&current)?, text(number)?)
        .ok_or("ERR increment would produce NaN or Infinity")?;
    *context.db().get_or_create::<Bytes>(key)? = sum.clone().into_bytes();
    context.db().changed(key);
    Ok(Reply::bulk(sum))
}

fn append(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let value = context.db().get_or_create::<Bytes>(&arguments[0])?;
    value.extend(&arguments[1]);
    let length = value.len();
    context.db().changed(&arguments[0]);
    Ok(Reply::len(length))
}

fn strlen(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::len(
        context
            .db()
            .get::<Bytes>(&arguments[0])?
            .map_or(0, Vec::len),
    ))
}

fn getrange(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (start, end) = (int(&arguments[1])?, int(&arguments[2])?);
    let value = context
        .db()
        .get::<Bytes>(&arguments[0])?
        .map_or(&[][..], |value| value);
    Ok(Reply::bulk(&value[string_range(start, end, value.len())]))
}

/// Like [`range`], but an end before the beginning stands for the first byte.
fn string_range(start: i64, end: i64, length: usize) -> Range<usize> {
    if start < 0 && end < 0 && start > end {
        return 0..0;
    }
    let first = i64::try_from(length).map_or(i64::MIN, |length| -length);
    range(start, end.max(first), length)
}

fn setrange(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let [key, offset, part] = arguments else {
        return Err(SYNTAX.into());
    };
    let offset = usize::try_from(int(offset)?).map_err(|_| "ERR offset is out of range")?;
    if part.is_empty() {
        return strlen(context, arguments);
    }
    context.db().get::<Bytes>(key)?;
    let end = offset.saturating_add(part.len());
    if end > MAX_BULK {
        return Err(TOO_LONG.into());
    }
    let value = context.db().get_or_create::<Bytes>(key)?;
    if value.len() < end {
        value.resize(end, 0);
    }
    value[offset..end].copy_from_slice(part);
    let length = value.len();
    context.db().changed(key);
    Ok(Reply::len(length))
}

/// The byte and the mask of a bit.
fn bit(offset: &[u8]) -> Result<(usize, u8), String> {
    let offset = parse_int(offset).and_then(|n| u32::try_from(n).ok());
    let offset = offset.ok_or("ERR bit offset is not an integer or out of range")?;
    Ok((offset as usize / 8, 0x80 >> (offset % 8)))
}

fn getbit(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (byte, mask) = bit(&arguments[1])?;
    let value = context.db().get::<Bytes>(&arguments[0])?;
    let byte = value
        .and_then(|value| value.get(byte))
        .copied()
        .unwrap_or(0);
    Ok(Reply::Int((byte & mask != 0).into()))
}

fn setbit(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let [key, offset, on] = arguments else {
        return Err(SYNTAX.into());
    };
    let (byte, mask) = bit(offset)?;
    let on = match &on[..] {
        b"0" => false,
        b"1" => true,
        _ => return Err("ERR bit is not an integer or out of range".into()),
    };
    let value = context.db().get_or_create::<Bytes>(key)?;
    let longer = value.len() <= byte;
    if longer {
        value.resize(byte + 1, 0);
    }
    let old = value[byte] & mask != 0;
    value[byte] = if on {
        value[byte] | mask
    } else {
        value[byte] & !mask
    };
    if longer || old != on {
        context.db().changed(key);
    }
    Ok(Reply::Int(old.into()))
}

fn bitcount(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (start, end, bits) = match &arguments[1..] {
        [] => (0, -1, false),
        [start, end] => (int(start)?, int(end)?, false),
        [start, end, unit] => {
            let (start, end) = (int(start)?, int(end)?);
            match &*option(unit) {
                "bit" => (start, end, true),
                "byte" => (start, end, false),
                _ => return Err(SYNTAX.into()),
            }
        }
        [_] | [_, _, _, _, ..] => return Err(SYNTAX.into()),
    };
    let value = context
        .db()
        .get::<Bytes>(&arguments[0])?
        .map_or(&[][..], |value| value);
    let count = if bits {
        let one = |i: &usize| value[i / 8] & (0x80 >> (i % 8)) != 0;
        string_range(start, end, value.len() * 8)
            .filter(one)
            .count()
    } else {
        value[string_range(start, end, value.len())]
            .iter()
            .map(|b| b.count_ones() as usize)
            .sum()
    };
    Ok(Reply::len(count))
}
