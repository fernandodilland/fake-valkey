use super::{ANY, Context, Handler, Outcome, SYNTAX, Scan, count, double, int, option, range};
use crate::{
    number::{format_double, parse_double},
    resp::Reply,
    state::{Bytes, Scores},
};
use std::cmp::Ordering;

pub(super) fn find(name: &str) -> Option<(Handler, usize, usize)> {
    Some(match name {
        "zadd" => (zadd, 3, ANY),
        "zcard" => (zcard, 1, 1),
        "zcount" => (zcount, 3, 3),
        "zincrby" => (zincrby, 3, 3),
        "zmscore" => (zmscore, 2, ANY),
        "zpopmax" => (|c, a| pop(c, a, true), 1, ANY),
        "zpopmin" => (|c, a| pop(c, a, false), 1, ANY),
        "zrange" => (|c, a| zrange(c, a, By::Rank, false), 3, ANY),
        "zrangebylex" => (|c, a| zrange(c, a, By::Lex, false), 3, ANY),
        "zrangebyscore" => (|c, a| zrange(c, a, By::Score, false), 3, ANY),
        "zrank" => (|c, a| rank(c, a, false), 2, 3),
        "zrem" => (zrem, 2, ANY),
        "zremrangebyrank" => (zremrangebyrank, 3, 3),
        "zremrangebyscore" => (zremrangebyscore, 3, 3),
        "zrevrange" => (|c, a| zrange(c, a, By::Rank, true), 3, ANY),
        "zrevrangebylex" => (|c, a| zrange(c, a, By::Lex, true), 3, ANY),
        "zrevrangebyscore" => (|c, a| zrange(c, a, By::Score, true), 3, ANY),
        "zrevrank" => (|c, a| rank(c, a, true), 2, 3),
        "zscan" => (zscan, 2, ANY),
        "zscore" => (zscore, 2, 2),
        _ => return None,
    })
}

const NOT_A_NUMBER: &str = "ERR resulting score is not a number (NaN)";

type Scored = (Bytes, f64);

/// The members from the lowest to the highest score.
fn sorted(context: &mut Context, key: &[u8]) -> Result<Vec<Scored>, String> {
    let scores = context.db().get::<Scores>(key)?;
    let mut members: Vec<_> = scores
        .into_iter()
        .flatten()
        .map(|(member, score)| (member.clone(), *score))
        .collect();
    members.sort_by(|a, b| {
        a.1.partial_cmp(&b.1)
            .unwrap_or(Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });
    Ok(members)
}

fn with_scores(members: Vec<Scored>) -> Reply {
    let pair = |(member, score)| (Reply::Bulk(member), Reply::Double(score));
    Reply::Pairs(members.into_iter().map(pair).collect())
}

fn remove(context: &mut Context, key: &[u8], members: &[Scored]) -> Outcome {
    if let Some(scores) = context
        .db()
        .get_mut::<Scores>(key)?
        .filter(|_| !members.is_empty())
    {
        for (member, _) in members {
            scores.remove(member);
        }
        context.db().changed(key);
    }
    Ok(Reply::len(members.len()))
}

#[derive(Default)]
#[allow(clippy::struct_excessive_bools)] // They mirror the options of the command.
struct Add {
    nx: bool,
    xx: bool,
    gt: bool,
    lt: bool,
    ch: bool,
    incr: bool,
}

fn zadd(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let mut add = Add::default();
    let mut rest = &arguments[1..];
    while let [name, others @ ..] = rest {
        match &*option(name) {
            "nx" => add.nx = true,
            "xx" => add.xx = true,
            "gt" => add.gt = true,
            "lt" => add.lt = true,
            "ch" => add.ch = true,
            "incr" => add.incr = true,
            _ => break,
        }
        rest = others;
    }
    let (pairs @ [_, ..], []) = rest.as_chunks::<2>() else {
        return Err(SYNTAX.into());
    };
    if add.nx && add.xx {
        return Err("ERR XX and NX options at the same time are not compatible".into());
    }
    if add.nx && (add.gt || add.lt) || add.gt && add.lt {
        return Err("ERR GT, LT, and/or NX options at the same time are not compatible".into());
    }
    if add.incr && pairs.len() > 1 {
        return Err("ERR INCR option supports a single increment-element pair".into());
    }
    let pairs: Vec<_> = pairs
        .iter()
        .map(|[score, member]| Ok((double(score)?, member)))
        .collect::<Result<_, String>>()?;

    let key = &arguments[0];
    if context.db().get::<Scores>(key)?.is_none() && add.xx {
        return Ok(if add.incr { Reply::Nil } else { Reply::Int(0) });
    }
    let (mut added, mut updated, mut last) = (0, 0, None);
    let scores = context.db().get_or_create::<Scores>(key)?;
    for (mut score, member) in pairs {
        let old = scores.get(member).copied();
        if add.incr {
            score += old.unwrap_or(0.0);
            if score.is_nan() {
                return Err(NOT_A_NUMBER.into());
            }
        }
        let allowed = match old {
            Some(old) => !(add.nx || add.gt && score <= old || add.lt && score >= old),
            None => !add.xx,
        };
        if !allowed {
            continue;
        }
        last = Some(score);
        match old {
            None => added += 1,
            #[allow(clippy::float_cmp)] // Any difference counts.
            Some(old) if old != score => updated += 1,
            Some(_) => continue,
        }
        scores.insert(member.clone(), score);
    }
    if added + updated > 0 {
        context.db().changed(key);
    }
    if add.incr {
        return Ok(last.map_or(Reply::Nil, Reply::Double));
    }
    Ok(Reply::len(if add.ch { added + updated } else { added }))
}

fn zincrby(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let [key, increment, member] = arguments else {
        return Err(SYNTAX.into());
    };
    let increment = double(increment)?;
    let old = context
        .db()
        .get::<Scores>(key)?
        .and_then(|scores| scores.get(member));
    let score = old.copied().unwrap_or(0.0) + increment;
    if score.is_nan() {
        return Err(NOT_A_NUMBER.into());
    }
    let old = context
        .db()
        .get_or_create::<Scores>(key)?
        .insert(member.clone(), score);
    if old != Some(score) {
        context.db().changed(key);
    }
    Ok(Reply::Double(score))
}

fn zrem(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let Some(scores) = context.db().get_mut::<Scores>(&arguments[0])? else {
        return Ok(Reply::Int(0));
    };
    let removed = arguments[1..]
        .iter()
        .filter(|member| scores.remove(*member).is_some())
        .count();
    if removed > 0 {
        context.db().changed(&arguments[0]);
    }
    Ok(Reply::len(removed))
}

fn zcard(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    Ok(Reply::len(
        context
            .db()
            .get::<Scores>(&arguments[0])?
            .map_or(0, Scores::len),
    ))
}

fn zscore(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let scores = context.db().get::<Scores>(&arguments[0])?;
    let score = scores.and_then(|scores| scores.get(&arguments[1]));
    Ok(score.map_or(Reply::Nil, |score| Reply::Double(*score)))
}

fn zmscore(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let scores = context.db().get::<Scores>(&arguments[0])?;
    let score = |member| scores.and_then(|scores| scores.get(member));
    let score = |member| score(member).map_or(Reply::Nil, |score| Reply::Double(*score));
    Ok(Reply::Array(arguments[1..].iter().map(score).collect()))
}

fn rank(context: &mut Context, arguments: &[Bytes], reverse: bool) -> Outcome {
    let with_score = match arguments.get(2) {
        None => false,
        Some(name) if option(name) == "withscore" => true,
        Some(_) => return Err(SYNTAX.into()),
    };
    let mut members = sorted(context, &arguments[0])?;
    if reverse {
        members.reverse();
    }
    let place = members
        .iter()
        .position(|(member, _)| *member == arguments[1]);
    Ok(match place {
        Some(i) if with_score => Reply::Array(vec![Reply::len(i), Reply::Double(members[i].1)]),
        Some(i) => Reply::len(i),
        None if with_score => Reply::NilArray,
        None => Reply::Nil,
    })
}

fn pop(context: &mut Context, arguments: &[Bytes], reverse: bool) -> Outcome {
    let limit = match &arguments[1..] {
        [] => None,
        [limit] => Some(count(limit)?),
        _ => return Err(SYNTAX.into()),
    };
    let mut members = sorted(context, &arguments[0])?;
    if reverse {
        members.reverse();
    }
    members.truncate(limit.unwrap_or(1));
    remove(context, &arguments[0], &members)?;
    if limit.is_some() {
        return Ok(with_scores(members));
    }
    // Without a count, the pair is not nested in any version of the protocol.
    let flat = |(member, score)| [Reply::Bulk(member), Reply::Double(score)];
    Ok(Reply::Array(members.into_iter().flat_map(flat).collect()))
}

/// The end of a range: a value and whether it is part of it.
struct Limit<T>(T, bool);

fn score_limit(argument: &[u8]) -> Result<Limit<f64>, String> {
    let exclusive = argument.strip_prefix(b"(");
    let number = match exclusive.unwrap_or(argument) {
        // Strange, but true.
        b"" => Some(0.0),
        number => parse_double(number),
    };
    Ok(Limit(
        number.ok_or("ERR min or max is not a float")?,
        exclusive.is_none(),
    ))
}

/// The lowest, the highest or a certain member.
enum Lex<'a> {
    Lowest,
    Highest,
    Member(&'a [u8]),
}

fn lex_limit(argument: &[u8]) -> Result<Limit<Lex<'_>>, String> {
    match argument {
        b"-" => Ok(Limit(Lex::Lowest, true)),
        b"+" => Ok(Limit(Lex::Highest, true)),
        [b'[', member @ ..] => Ok(Limit(Lex::Member(member), true)),
        [b'(', member @ ..] => Ok(Limit(Lex::Member(member), false)),
        _ => Err("ERR min or max not valid string range item".into()),
    }
}

fn retain_scores(members: &mut Vec<Scored>, low: &[u8], high: &[u8]) -> Result<(), String> {
    let (low, high) = (score_limit(low)?, score_limit(high)?);
    members.retain(|(_, score)| {
        (*score > low.0 || low.1 && *score >= low.0)
            && (*score < high.0 || high.1 && *score <= high.0)
    });
    Ok(())
}

fn retain_lex(members: &mut Vec<Scored>, low: &[u8], high: &[u8]) -> Result<(), String> {
    let (low, high) = (lex_limit(low)?, lex_limit(high)?);
    let compare = |member: &Bytes, limit: &Limit<Lex>| match limit.0 {
        Lex::Lowest => Ordering::Greater,
        Lex::Highest => Ordering::Less,
        Lex::Member(other) => member.as_slice().cmp(other),
    };
    members.retain(|(member, _)| {
        let (from, to) = (compare(member, &low), compare(member, &high));
        (from.is_gt() || low.1 && from.is_eq()) && (to.is_lt() || high.1 && to.is_eq())
    });
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum By {
    Rank,
    Score,
    Lex,
}

fn zrange(context: &mut Context, arguments: &[Bytes], mut by: By, mut reverse: bool) -> Outcome {
    let [key, low, high, options @ ..] = arguments else {
        return Err(SYNTAX.into());
    };
    let (mut scores, mut limit, mut options) = (false, None, options);
    while let [name, rest @ ..] = options {
        options = match (&*option(name), rest) {
            ("withscores", rest) => {
                scores = true;
                rest
            }
            ("limit", [offset, count, rest @ ..]) => {
                limit = Some((int(offset)?, int(count)?));
                rest
            }
            // The other commands have a fixed order.
            ("rev", rest) if context.name == "zrange" => {
                reverse = true;
                rest
            }
            ("byscore", rest) if context.name == "zrange" => {
                by = By::Score;
                rest
            }
            ("bylex", rest) if context.name == "zrange" => {
                by = By::Lex;
                rest
            }
            _ => return Err(SYNTAX.into()),
        };
    }
    if limit.is_some() && by == By::Rank {
        return Err(
            "ERR syntax error, LIMIT is only supported in combination with either BYSCORE \
                    or BYLEX"
                .into(),
        );
    }
    if scores && by == By::Lex {
        return Err("ERR syntax error, WITHSCORES not supported in combination with BYLEX".into());
    }

    let ranks = if by == By::Rank {
        Some((int(low)?, int(high)?))
    } else {
        None
    };
    // Reversed ranges start with the highest value.
    let (low, high) = if reverse { (high, low) } else { (low, high) };
    // Limits are checked even if there is nothing to search in.
    match by {
        By::Rank => {}
        By::Score => retain_scores(&mut Vec::new(), low, high)?,
        By::Lex => retain_lex(&mut Vec::new(), low, high)?,
    }
    let mut members = sorted(context, key)?;
    match by {
        By::Rank => {}
        By::Score => retain_scores(&mut members, low, high)?,
        By::Lex => retain_lex(&mut members, low, high)?,
    }
    if reverse {
        members.reverse();
    }
    if let Some((start, stop)) = ranks {
        members = members[range(start, stop, members.len())].to_vec();
    }
    if let Some((offset, count)) = limit {
        let offset = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(members.len());
        members.drain(..offset);
        members.truncate(usize::try_from(count).unwrap_or(usize::MAX));
    }
    if scores {
        return Ok(with_scores(members));
    }
    Ok(Reply::array(members.into_iter().map(|(member, _)| member)))
}

fn zcount(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    retain_scores(&mut Vec::new(), &arguments[1], &arguments[2])?;
    let mut members = sorted(context, &arguments[0])?;
    retain_scores(&mut members, &arguments[1], &arguments[2])?;
    Ok(Reply::len(members.len()))
}

fn zremrangebyscore(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    retain_scores(&mut Vec::new(), &arguments[1], &arguments[2])?;
    let mut members = sorted(context, &arguments[0])?;
    retain_scores(&mut members, &arguments[1], &arguments[2])?;
    remove(context, &arguments[0], &members)
}

fn zremrangebyrank(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let (start, stop) = (int(&arguments[1])?, int(&arguments[2])?);
    let members = sorted(context, &arguments[0])?;
    remove(
        context,
        &arguments[0],
        &members[range(start, stop, members.len())],
    )
}

fn zscan(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let scan = Scan::parse(&arguments[1], &arguments[2..])?;
    if scan.kind.is_some() || scan.no_values {
        return Err(SYNTAX.into());
    }
    let empty = Scores::new();
    let scores = context.db().get::<Scores>(&arguments[0])?.unwrap_or(&empty);
    let (next, page) = scan.page(scores.iter(), 128);
    let flat =
        |(member, score): (&Bytes, &f64)| [member.clone(), format_double(*score).into_bytes()];
    Ok(Reply::Array(vec![
        next,
        Reply::array(page.into_iter().flat_map(flat)),
    ]))
}
