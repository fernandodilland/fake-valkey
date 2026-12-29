use super::{ANY, Context, Handler, NOT_INTEGER, Outcome, SYNTAX, count, int, option, range};
use crate::{
    number::{parse_double, parse_int},
    resp::Reply,
    state::{Bytes, List},
};

pub(super) fn find(name: &str) -> Option<(Handler, usize, usize)> {
    Some(match name {
        "blmove" => (blmove, 5, 5),
        "blpop" => (|c, a| blocking_pop(c, a, End::Left), 2, ANY),
        "brpop" => (|c, a| blocking_pop(c, a, End::Right), 2, ANY),
        "lindex" => (lindex, 2, 2),
        "linsert" => (linsert, 4, 4),
        "llen" => (llen, 1, 1),
        "lmove" => (lmove, 4, 4),
        "lpop" => (|c, a| pop(c, a, End::Left), 1, 2),
        "lpos" => (lpos, 2, ANY),
        "lpush" => (|c, a| push(c, a, End::Left, false), 2, ANY),
        "lpushx" => (|c, a| push(c, a, End::Left, true), 2, ANY),
        "lrange" => (lrange, 3, 3),
        "lrem" => (lrem, 3, 3),
        "lset" => (lset, 3, 3),
        "ltrim" => (ltrim, 3, 3),
        "rpop" => (|c, a| pop(c, a, End::Right), 1, 2),
        "rpoplpush" => (
            |c, a| transfer(c, &a[0], &a[1], End::Right, End::Left),
            2,
            2,
        ),
        "rpush" => (|c, a| push(c, a, End::Right, false), 2, ANY),
        "rpushx" => (|c, a| push(c, a, End::Right, true), 2, ANY),
        _ => return None,
    })
}

#[derive(Clone, Copy)]
enum End {
    Left,
    Right,
}

impl End {
    fn parse(argument: &[u8]) -> Result<Self, String> {
        match &*option(argument) {
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            _ => Err(SYNTAX.into()),
        }
    }

    fn push(self, list: &mut List, element: Bytes) {
        match self {
            Self::Left => list.push_front(element),
            Self::Right => list.push_back(element),
        }
    }

    fn pop(self, list: &mut List) -> Option<Bytes> {
        match self {
            Self::Left => list.pop_front(),
            Self::Right => list.pop_back(),
        }
    }
}

/// The position of an element, which may be counted from the end.
fn place(index: i64, length: usize) -> Option<usize> {
    let back = usize::try_from(index.unsigned_abs()).ok()?;
    if index < 0 {
        length.checked_sub(back)
    } else {
        Some(back).filter(|i| *i < length)
    }
}

fn push(context: &mut Context, arguments: &[Bytes], end: End, existing: bool) -> Outcome {
    if existing && context.db().get::<List>(&arguments[0])?.is_none() {
        return Ok(Reply::Int(0));
    }
    let list = context.db().get_or_create::<List>(&arguments[0])?;
    for element in &arguments[1..] {
        end.push(list, element.clone());
    }
    let length = list.len();
    context.db().changed(&arguments[0]);
    Ok(Reply::len(length))
}

fn pop(context: &mut Context, arguments: &[Bytes], end: End) -> Outcome {
    let limit = arguments
        .get(1)
        .map(|argument| count(argument))
        .transpose()?;
    let Some(list) = context.db().get_mut::<List>(&arguments[0])? else {
        return Ok(if limit.is_some() {
            Reply::NilArray
        } else {
            Reply::Nil
        });
    };
    let taken: Vec<_> = (0..limit.unwrap_or(1))
        .map_while(|_| end.pop(list))
        .collect();
    if !taken.is_empty() {
        context.db().changed(&arguments[0]);
    }
    Ok(if limit.is_some() {
        Reply::array(taken)
    } else {
        Reply::maybe(taken.first())
    })
}

fn seconds(argument: &[u8]) -> Result<f64, String> {
    let seconds = parse_double(argument).filter(|seconds| seconds.is_finite());
    let seconds = seconds.ok_or("ERR timeout is not a float or out of range")?;
    if seconds < 0.0 {
        return Err("ERR timeout is negative".into());
    }
    if seconds > 9e15 {
        return Err("ERR timeout is out of range".into());
    }
    Ok(seconds)
}

fn blocking_pop(context: &mut Context, arguments: &[Bytes], end: End) -> Outcome {
    let [keys @ .., timeout] = arguments else {
        return Err(SYNTAX.into());
    };
    let seconds = seconds(timeout)?;
    for key in keys {
        if let Some(element) = context
            .db()
            .get_mut::<List>(key)?
            .and_then(|list| end.pop(list))
        {
            context.db().changed(key);
            return Ok(Reply::array([key, &element]));
        }
    }
    Ok(Reply::Wait(seconds))
}

fn transfer(
    context: &mut Context,
    source: &[u8],
    destination: &[u8],
    from: End,
    to: End,
) -> Outcome {
    if context.db().get::<List>(source)?.is_none() {
        return Ok(Reply::Nil);
    }
    context.db().get::<List>(destination)?;
    let element = context
        .db()
        .get_mut::<List>(source)?
        .and_then(|list| from.pop(list));
    let Some(element) = element else {
        return Ok(Reply::Nil);
    };
    // First the destination, so that a list keeps its expiry when it rotates.
    to.push(
        context.db().get_or_create::<List>(destination)?,
        element.clone(),
    );
    context.db().changed(destination);
    context.db().changed(source);
    Ok(Reply::Bulk(element))
}

fn lmove(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (from, to) = (End::parse(&arguments[2])?, End::parse(&arguments[3])?);
    transfer(context, &arguments[0], &arguments[1], from, to)
}

fn blmove(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (from, to) = (End::parse(&arguments[2])?, End::parse(&arguments[3])?);
    let seconds = seconds(&arguments[4])?;
    Ok(
        match transfer(context, &arguments[0], &arguments[1], from, to)? {
            Reply::Nil => Reply::Wait(seconds),
            moved => moved,
        },
    )
}

fn llen(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::len(
        context
            .db()
            .get::<List>(&arguments[0])?
            .map_or(0, List::len),
    ))
}

fn lrange(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (start, stop) = (int(&arguments[1])?, int(&arguments[2])?);
    let list = context.db().get::<List>(&arguments[0])?;
    Ok(Reply::array(list.into_iter().flat_map(|list| {
        list.range(range(start, stop, list.len()))
    })))
}

fn lindex(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let list = context.db().get::<List>(&arguments[0])?;
    let index = parse_int(&arguments[1]);
    let Some(list) = list else {
        return Ok(Reply::Nil);
    };
    let index = index.ok_or(NOT_INTEGER)?;
    Ok(Reply::maybe(
        place(index, list.len()).and_then(|i| list.get(i)),
    ))
}

fn lset(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let list = context
        .db()
        .get_mut::<List>(&arguments[0])?
        .ok_or("ERR no such key")?;
    let index = int(&arguments[1])?;
    let place = place(index, list.len()).ok_or("ERR index out of range")?;
    list[place].clone_from(&arguments[2]);
    context.db().changed(&arguments[0]);
    Ok(Reply::OK)
}

fn linsert(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let after = match &*option(&arguments[1]) {
        "after" => 1,
        "before" => 0,
        _ => return Err(SYNTAX.into()),
    };
    let Some(list) = context.db().get_mut::<List>(&arguments[0])? else {
        return Ok(Reply::Int(0));
    };
    let Some(place) = list.iter().position(|element| *element == arguments[2]) else {
        return Ok(Reply::Int(-1));
    };
    list.insert(place + after, arguments[3].clone());
    let length = list.len();
    context.db().changed(&arguments[0]);
    Ok(Reply::len(length))
}

fn lrem(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let limit = int(&arguments[1])?;
    let Some(list) = context.db().get_mut::<List>(&arguments[0])? else {
        return Ok(Reply::Int(0));
    };
    let most = match limit {
        0 => usize::MAX,
        _ => usize::try_from(limit.unsigned_abs()).unwrap_or(usize::MAX),
    };
    let equal = |i: &usize| list[*i] == arguments[2];
    let places: Vec<_> = if limit < 0 {
        (0..list.len()).rev().filter(equal).take(most).collect()
    } else {
        let mut places: Vec<_> = (0..list.len()).filter(equal).take(most).collect();
        places.reverse();
        places
    };
    // From the end, so that the other positions stay valid.
    for place in &places {
        list.remove(*place);
    }
    if !places.is_empty() {
        context.db().changed(&arguments[0]);
    }
    Ok(Reply::len(places.len()))
}

fn ltrim(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (start, stop) = (int(&arguments[1])?, int(&arguments[2])?);
    if let Some(list) = context.db().get_mut::<List>(&arguments[0])? {
        let range = range(start, stop, list.len());
        list.truncate(range.end);
        list.drain(..range.start);
        context.db().changed(&arguments[0]);
    }
    Ok(Reply::OK)
}

fn lpos(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (mut rank, mut limit, mut longest) = (1, None, 0);
    let (options, []) = arguments[2..].as_chunks::<2>() else {
        return Err(SYNTAX.into());
    };
    for [name, value] in options {
        let natural = |message: &str| {
            parse_int(value)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or(message.to_owned())
        };
        match &*option(name) {
            "rank" => {
                rank = int(value)?;
                if rank == 0 {
                    return Err(
                        "ERR RANK can't be zero: use 1 to start from the first match, 2 \
                                from the second ... or use negative to start from the end of the \
                                list"
                            .into(),
                    );
                }
                if rank == i64::MIN {
                    return Err("ERR value is out of range, value must between \
                                -9223372036854775807 and 9223372036854775807"
                        .into());
                }
            }
            "count" => limit = Some(natural("ERR COUNT can't be negative")?),
            "maxlen" => longest = natural("ERR MAXLEN can't be negative")?,
            _ => return Err(SYNTAX.into()),
        }
    }
    let missing = if limit.is_some() {
        Reply::Array(Vec::new())
    } else {
        Reply::Nil
    };
    let Some(list) = context.db().get::<List>(&arguments[0])? else {
        return Ok(missing);
    };
    let longest = if longest == 0 { usize::MAX } else { longest };
    let skip = usize::try_from(rank.unsigned_abs() - 1).unwrap_or(usize::MAX);
    let equal = |i: &usize| list[*i] == arguments[1];
    let most = match limit {
        None => 1,
        Some(0) => usize::MAX,
        Some(limit) => limit,
    };
    let found: Vec<_> = if rank > 0 {
        (0..list.len())
            .take(longest)
            .filter(equal)
            .skip(skip)
            .take(most)
            .collect()
    } else {
        (0..list.len())
            .rev()
            .take(longest)
            .filter(equal)
            .skip(skip)
            .take(most)
            .collect()
    };
    let mut found = found.into_iter().map(Reply::len);
    Ok(if limit.is_some() {
        Reply::Array(found.collect())
    } else {
        found.next().unwrap_or(missing)
    })
}
