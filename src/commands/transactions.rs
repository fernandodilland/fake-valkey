use super::{ANY, Context, Handler, Outcome, execute, find as find_any, option};
use crate::{
    resp::Reply,
    state::{Bytes, Transaction},
};

pub(super) fn find(name: &str) -> Option<(Handler, usize, usize)> {
    Some(match name {
        "discard" => (discard, 0, 0),
        "exec" => (exec, 0, 0),
        "multi" => (multi, 0, 0),
        "unwatch" => (unwatch, 0, 0),
        "watch" => (watch, 1, ANY),
        _ => return None,
    })
}

fn multi(context: &mut Context, _: &[Bytes]) -> Outcome {
    context.session.transaction = Some(Transaction::default());
    Ok(Reply::OK)
}

fn discard(context: &mut Context, _: &[Bytes]) -> Outcome {
    context
        .session
        .transaction
        .take()
        .ok_or("ERR DISCARD without MULTI")?;
    context.session.watched.clear();
    Ok(Reply::OK)
}

fn watch(context: &mut Context, arguments: &[Bytes]) -> Outcome {
    let database = context.session.database;
    for key in arguments {
        let watched = &mut context.session.watched;
        if !watched
            .iter()
            .any(|(db, other, _)| *db == database && other == key)
        {
            let version = context.state.databases[database].version(key);
            watched.push((database, key.clone(), version));
        }
    }
    Ok(Reply::OK)
}

fn unwatch(context: &mut Context, _: &[Bytes]) -> Outcome {
    context.session.watched.clear();
    Ok(Reply::OK)
}

fn exec(context: &mut Context, _: &[Bytes]) -> Outcome {
    let transaction = context
        .session
        .transaction
        .take()
        .ok_or("ERR EXEC without MULTI")?;
    let watched = std::mem::take(&mut context.session.watched);
    if transaction.broken {
        return Err("EXECABORT Transaction discarded because of previous errors.".into());
    }
    let databases = &context.state.databases;
    if watched
        .iter()
        .any(|(db, key, version)| databases[*db].version(key) != *version)
    {
        return Ok(Reply::NilArray);
    }
    let mut replies = Vec::new();
    for command in transaction.commands {
        let name = option(&command[0]);
        // It was checked when it was added.
        let Some((handler, ..)) = find_any(&name) else {
            continue;
        };
        let reply = execute(
            context.state,
            context.session,
            &name,
            handler,
            &command[1..],
        );
        replies.push(match reply {
            // Nothing waits inside a transaction.
            Reply::Wait(_) if name == "blmove" => Reply::Nil,
            Reply::Wait(_) => Reply::NilArray,
            reply => reply,
        });
    }
    Ok(Reply::Array(replies))
}
