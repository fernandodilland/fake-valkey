//! An in-process Valkey and Redis server for tests, with a clock you control.
//!
//! Code that uses Valkey is hard to test: a real server has to be installed,
//! started and cleaned between tests, and checking that something expires means
//! waiting for it. This crate starts a server inside the test itself. It listens on a local port and speaks the real protocol, so your
//! code and your client library stay as they are.
//!
//! ```
//! use fake_valkey::FakeValkey;
//! use redis::Commands;
//! use std::time::Duration;
//!
//! let server = FakeValkey::start();
//! let client = redis::Client::open(server.url())?;
//! let mut connection = client.get_connection()?;
//!
//! let _: () = connection.set_ex("session", "ana", 3600)?;
//! server.advance(Duration::from_secs(3600));
//!
//! let session: Option<String> = connection.get("session")?;
//! assert_eq!(session, None);
//! # Ok::<(), redis::RedisError>(())
//! ```
//!
//! Every server is independent and stops when it is dropped, so tests can run in
//! parallel. It works with blocking and asynchronous clients alike, because it
//! runs in its own threads and does not need a runtime.
//!
//! # Testing failures
//!
//! [`fail_with`](FakeValkey::fail_with) makes commands return an error, and
//! [`disconnect_clients`](FakeValkey::disconnect_clients) cuts the connections.
//!
//! # How faithful it is
//!
//! The replies, including the error messages, are compared with those of Valkey 9
//! and Redis 8 by running long random sequences of commands on both sides. These
//! are the known differences:
//!
//! - Commands that are not in the list below return an error that says so. They
//!   are never ignored.
//! - The order of the elements of sets, hashes and scans differs. It is not
//!   specified by the real servers either.
//! - `INCRBYFLOAT` and `HINCRBYFLOAT` calculate in decimal, while real servers can
//!   show rounding errors in the last digits.
//! - Like Valkey, and unlike Redis, a `MULTI` or `WATCH` inside a transaction makes
//!   `EXEC` fail.
//! - Several clients that wait with `BLPOP` for the same list are not served in
//!   order of arrival.
//! - Any user and password are accepted.
//! - Nothing is written to disk, and there are no memory limits.
//!
//! # Commands
//!
//! - **Strings:** `APPEND`, `BITCOUNT`, `DECR`, `DECRBY`, `DELIFEQ`, `GET`,
//!   `GETBIT`, `GETDEL`, `GETEX`, `GETRANGE`, `GETSET`, `INCR`, `INCRBY`,
//!   `INCRBYFLOAT`, `MGET`, `MSET`, `MSETNX`, `PSETEX`, `SET`, `SETBIT`, `SETEX`,
//!   `SETNX`, `SETRANGE`, `STRLEN`.
//! - **Hashes:** `HDEL`, `HEXISTS`, `HGET`, `HGETALL`, `HINCRBY`, `HINCRBYFLOAT`,
//!   `HKEYS`, `HLEN`, `HMGET`, `HMSET`, `HSCAN`, `HSET`, `HSETNX`, `HSTRLEN`,
//!   `HVALS`.
//! - **Lists:** `BLMOVE`, `BLPOP`, `BRPOP`, `LINDEX`, `LINSERT`, `LLEN`, `LMOVE`,
//!   `LPOP`, `LPOS`, `LPUSH`, `LPUSHX`, `LRANGE`, `LREM`, `LSET`, `LTRIM`, `RPOP`,
//!   `RPOPLPUSH`, `RPUSH`, `RPUSHX`.
//! - **Sets:** `SADD`, `SCARD`, `SDIFF`, `SDIFFSTORE`, `SINTER`, `SINTERCARD`,
//!   `SINTERSTORE`, `SISMEMBER`, `SMEMBERS`, `SMISMEMBER`, `SMOVE`, `SPOP`,
//!   `SRANDMEMBER`, `SREM`, `SSCAN`, `SUNION`, `SUNIONSTORE`.
//! - **Sorted sets:** `ZADD`, `ZCARD`, `ZCOUNT`, `ZINCRBY`, `ZMSCORE`, `ZPOPMAX`,
//!   `ZPOPMIN`, `ZRANGE`, `ZRANGEBYLEX`, `ZRANGEBYSCORE`, `ZRANK`, `ZREM`,
//!   `ZREMRANGEBYRANK`, `ZREMRANGEBYSCORE`, `ZREVRANGE`, `ZREVRANGEBYLEX`,
//!   `ZREVRANGEBYSCORE`, `ZREVRANK`, `ZSCAN`, `ZSCORE`.
//! - **Keys:** `COPY`, `DBSIZE`, `DEL`, `EXISTS`, `EXPIRE`, `EXPIREAT`,
//!   `EXPIRETIME`, `FLUSHALL`, `FLUSHDB`, `KEYS`, `PERSIST`, `PEXPIRE`,
//!   `PEXPIREAT`, `PEXPIRETIME`, `PTTL`, `RANDOMKEY`, `RENAME`, `RENAMENX`, `SCAN`,
//!   `TOUCH`, `TTL`, `TYPE`, `UNLINK`.
//! - **Transactions:** `DISCARD`, `EXEC`, `MULTI`, `UNWATCH`, `WATCH`.
//! - **Publish and subscribe:** `PSUBSCRIBE`, `PUBLISH`, `PUBSUB` (`CHANNELS`,
//!   `NUMPAT` and `NUMSUB`), `PUNSUBSCRIBE`, `SUBSCRIBE`, `UNSUBSCRIBE`.
//! - **Connection and server:** `AUTH`, `CLIENT` (`GETNAME`, `ID`, `NO-EVICT`,
//!   `NO-TOUCH`, `SETINFO` and `SETNAME`), `COMMAND` (always empty), `ECHO`,
//!   `HELLO`, `INFO`, `PING`, `QUIT`, `RESET`, `SELECT`, `TIME`.
//!
//! Streams, scripts and cluster mode are not available. Use a real server for
//! those.

mod commands;
mod number;
mod pattern;
mod resp;
mod server;
mod state;

pub use server::FakeValkey;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
