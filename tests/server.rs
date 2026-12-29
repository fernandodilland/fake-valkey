//! Runs the same random commands here and in a real server.
//!
//! ```sh
//! VALKEY_SERVER=/usr/bin/valkey-server cargo test --test server -- --ignored
//! ```
mod support;

use fake_valkey::FakeValkey;
use std::thread::scope;
use support::{Client, RealServer, Reply};

/// Words that start with `$` are replaced by a random value of their kind. The
/// order of the replies of commands that start with `~` is not specified.
const COMMANDS: &[&str] = &[
    "append $s $v",
    "bitcount $s",
    "bitcount $s $i $i",
    "bitcount $s $i $i bit",
    "decr $s",
    "decrby $s $n",
    "get $s",
    "getbit $s $n",
    "getdel $s",
    "getex $s",
    "getex $s exat $e",
    "getex $s persist",
    "getrange $s $i $i",
    "getset $s $v",
    "incr $s",
    "incrby $s $n",
    "incrbyfloat $h $g",
    "incrbyfloat $u $g",
    "set $u $g",
    "mget $s $h $s",
    "mset $s $v $s $v",
    "mset $s $v $s",
    "msetnx $s $v $s $v",
    "set $s $n",
    "set $s $v",
    "set $s $v $o",
    "set $s $v $o $o",
    "set $s $v exat $w",
    "set $s $v pxat $w nx",
    "set $s $v ex $j",
    "setbit $s $n $n",
    "setex $s $j $v",
    "setnx $s $v",
    "setrange $s $i $v",
    "strlen $s",
    "hdel $h $m $m",
    "hexists $h $m",
    "hget $h $m",
    "~hgetall $h",
    "hincrby $h $m $n",
    "hincrbyfloat $h u $g",
    "~hkeys $h",
    "hlen $h",
    "hmget $h $m $m",
    "hmset $h $m $n",
    "~hscan $h 0 count 1000",
    "~hscan $h 0 match $p novalues",
    "hset $h $m $n $m $v",
    "hset $h $m $v $m",
    "hsetnx $h $m $v",
    "hstrlen $h $m",
    "~hvals $h",
    "lindex $l $i",
    "linsert $l before $m $v",
    "linsert $l after $m $m",
    "linsert $l near $m $m",
    "llen $l",
    "lmove $l $l left right",
    "lmove $l $l right $o",
    "lpop $l",
    "lpop $l $n",
    "lpos $l $m",
    "lpos $l $m rank $i",
    "lpos $l $m rank $i count $n",
    "lpos $l $m count 0 maxlen $n",
    "lpush $l $m $m $m",
    "lpushx $l $m",
    "lrange $l $i $i",
    "lrem $l $i $m",
    "lset $l $i $m",
    "ltrim $l $i $i",
    "rpop $l",
    "rpop $l $n",
    "rpoplpush $l $l",
    "rpush $l $m $m",
    "rpushx $l $m $m",
    "sadd $t $m $m",
    "scard $t",
    "~sdiff $t $t $t",
    "sdiffstore $t $t $t",
    "~sinter $t $t",
    "sintercard 2 $t $t",
    "sintercard 2 $t $t limit $n",
    "sintercard $n $t",
    "sinterstore $t $t $t",
    "sismember $t $m",
    "~smembers $t",
    "smismember $t $m $m",
    "smove $t $t $m",
    "~spop $t 100",
    "~srandmember $t 100",
    "srem $t $m $m",
    "~sscan $t 0 match $p count 1000",
    "~sunion $t $t",
    "sunionstore $t $t $t",
    "zadd $z $f $m",
    "zadd $z $f $m $f $m",
    "zadd $z $o $f $m",
    "zadd $z $o $o $f $m",
    "zadd $z $o $o ch $f $m $f $m",
    "zadd $z incr $o $f $m",
    "zadd $x 0 $m 0 $m 0 $m",
    "zrem $x $m",
    "zcard $z",
    "zcount $z $r $r",
    "zincrby $z $f $m",
    "zmscore $z $m $m",
    "zpopmax $z",
    "zpopmin $z",
    "zpopmin $z $n",
    "zrange $z $i $i",
    "zrange $z $i $i withscores",
    "zrange $z $i $i rev withscores",
    "zrange $z $i $i limit 0 1",
    "zrange $z $r $r byscore",
    "zrange $z $r $r byscore rev limit $i $i withscores",
    "zrange $x $b $b bylex",
    "zrange $x $b $b bylex withscores",
    "zrangebylex $x $b $b limit $i $i",
    "zrangebyscore $z $r $r withscores limit $i $i",
    "zrank $z $m",
    "zrank $z $m withscore",
    "zrem $z $m $m",
    "zremrangebyrank $z $i $i",
    "zremrangebyscore $z $r $r",
    "zrevrange $z $i $i withscores",
    "zrevrangebylex $x $b $b",
    "zrevrangebyscore $z $r $r",
    "zrevrank $z $m",
    "~zscan $z 0 count 1000",
    "zscore $z $m",
    "copy $k $k",
    "copy $k $k replace",
    "copy $k $k db $n",
    "dbsize",
    "del $k",
    "exists $k $k",
    "expireat $k $e",
    "expireat $k $e $o",
    "expireat $k $e $o $o",
    "expire $k $j",
    "pexpire $k -1",
    "expiretime $k",
    "pexpiretime $k",
    "~keys *",
    "~keys $p",
    "persist $k",
    "rename $k $k",
    "renamenx $k $k",
    "~scan 0 count 1000",
    "~scan 0 count 1000 type $y",
    "scan x",
    "scan 0 count 0",
    "touch $k",
    "type $k",
    "unlink $k $k",
    "echo $v",
    "ping",
    "ping $v",
    "select $n",
    "select 0",
    "get",
    "multi",
    "exec",
    "discard",
    "watch $k",
    "unwatch",
];

struct Random(u64);

impl Random {
    fn pick<'a>(&mut self, options: &[&'a str]) -> &'a str {
        // An xorshift generator.
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        options[usize::try_from(self.0 >> 33).unwrap() % options.len()]
    }

    /// Replaces the words that start with `$`.
    fn fill(&mut self, word: &str) -> String {
        const KEYS: &[&str] = &[
            "s1", "s2", "s3", "h1", "h2", "l1", "l2", "t1", "t2", "t3", "z1", "z2",
        ];
        const NUMBERS: &[&str] = &[
            "0",
            "1",
            "2",
            "3",
            "7",
            "10",
            "100",
            "-1",
            "-5",
            "01",
            "+1",
            "1.5",
            "abc",
            "9223372036854775807",
            "-9223372036854775808",
            "9223372036854775808",
        ];
        const DOUBLES: &[&str] = &[
            "0", "1", "2", "3", "-1", "1.5", "0.1", "2.25", "-0.5", "1000000", "1e3", "inf",
            "-inf", "abc", "1e17", "0.000001", "nan",
        ];
        let Some(kind) = word.strip_prefix('$') else {
            return word.into();
        };
        if kind == "u" {
            return self.pick(&["u1", "u2"]).into();
        }
        if kind == "x" {
            // All members have the same score. Otherwise, ranges of members are
            // not specified.
            return self.pick(&["x1", "x2"]).into();
        }
        if matches!(kind, "s" | "h" | "l" | "t" | "z") {
            let key = self.pick(KEYS);
            // Sometimes, a key of another type.
            let any = self.pick(&["no", "no", "no", "no", "no", "no", "no", "no", "no", "yes"]);
            return if any == "yes" {
                key.into()
            } else {
                kind.to_owned() + self.pick(&["1", "2"])
            };
        }
        self.pick(match kind {
            "k" => KEYS,
            "n" => NUMBERS,
            "f" => DOUBLES,
            // Without the rounding errors that real servers have.
            "g" => &[
                "0", "1", "0.5", "-2.25", "1e3", "-1.5e1", "3.125", "inf", "abc", "nan", "",
            ],
            "i" => &["0", "1", "2", "3", "5", "-1", "-2", "-3", "-9", "x"],
            "v" => &["", "a", "hello", "ñ", "12", "-3", "4.5", "a\r\nb", "x x"],
            "m" => &["a", "b", "c", "d", "ab", "", "1"],
            "o" => &[
                "nx", "xx", "gt", "lt", "ch", "GET", "keepttl", "left", "string", "hash", "zset",
                "incr", "ex",
            ],
            // Relative times are never the same on both sides.
            "j" => &["0", "-1", "x", "1.5", "9223372036854775807"],
            // Redis counts keys that are born expired until it finds them.
            "w" => &["4102444800000", "4102444801000", "0", "-1", "x"],
            "y" => &["string", "hash", "list", "set", "zset", "stream"],
            "e" => &[
                "4102444800",
                "4102444800000",
                "4102444801",
                "1",
                "0",
                "-1",
                "x",
            ],
            "p" => &["*", "a*", "?", "[a-b]", "s?", "[^s]*", "\\a", ""],
            "r" => &["-inf", "+inf", "0", "1", "(1", "2", "(2", "1.5", "x", "("],
            "b" => &["-", "+", "[a", "(a", "[c", "(c", "[ab", "[", "x"],
            _ => panic!("unknown kind {word}"),
        })
        .into()
    }
}

/// Runs commands in two connections on both sides.
fn compare(real: &RealServer, seed: u64, version: u8) {
    let fake = FakeValkey::start();
    let mut random = Random(seed);
    let connect = |address| [Client::connect(address), Client::connect(address)];
    let (mut reals, mut fakes) = (connect(real.address), connect(fake.address()));
    // The databases of the real server are shared with other seeds.
    if version == 3 {
        for client in reals.iter_mut().chain(&mut fakes) {
            client.run("hello 3");
        }
    }
    reals[0].run("flushall");
    let (mut last, mut transaction) = (Vec::new(), [false; 2]);
    for _ in 0..12_000 {
        let command = random.pick(COMMANDS);
        let (unordered, command) = command
            .strip_prefix('~')
            .map_or((false, command), |command| (true, command));
        let arguments: Vec<_> = command.split(' ').map(|word| random.fill(word)).collect();
        let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
        let client = usize::from(random.pick(&["0", "0", "0", "1"]) == "1");
        // Redis and Valkey do not agree on these inside a transaction.
        if transaction[client] && ["multi", "watch"].contains(&arguments[0]) {
            continue;
        }
        transaction[client] = match command {
            "multi" => true,
            "exec" | "discard" => false,
            _ => transaction[client],
        };
        reals[client].send(&arguments);
        fakes[client].send(&arguments);
        let (mut expected, mut found) = (reals[client].receive(), fakes[client].receive());
        if unordered || command == "exec" {
            (expected, found) = (expected.sorted(), found.sorted());
        }
        last.push(format!("{client}> {arguments:?}\n   {expected:?}"));
        let recent = &last[last.len().saturating_sub(25)..];
        assert_eq!(
            found,
            expected,
            "seed {seed}, version {version}\n{}",
            recent.join("\n")
        );
    }
}

#[test]
#[ignore = "needs a server"]
fn random_commands_have_the_same_replies() {
    scope(|scope| {
        for seed in 1..=4 {
            for version in [2, 3] {
                scope.spawn(move || compare(&RealServer::start(), seed * 7919, version));
            }
        }
    });
}

/// Runs the same commands on both sides, in one connection each.
fn same(commands: &[&str]) {
    let (real, fake) = (RealServer::start(), FakeValkey::start());
    let (mut real, mut fake) = (
        Client::connect(real.address),
        Client::connect(fake.address()),
    );
    for command in commands {
        assert_eq!(fake.run(command), real.run(command), "{command}");
    }
}

#[test]
#[ignore = "needs a server"]
fn subscriptions_have_the_same_replies() {
    same(&[
        "unsubscribe",
        "publish c 1",
        "subscribe c",
        "ping",
        "get x",
        "psubscribe c*",
        "unsubscribe",
        "punsubscribe c*",
        "ping",
        "subscribe c",
        "get x",
        "pubsub channels",
        "pubsub channels x*",
        "pubsub numsub c d",
        "pubsub numpat",
        "reset",
        "ping",
    ]);
}

#[test]
#[ignore = "needs a server"]
fn blocking_commands_have_the_same_replies() {
    same(&[
        "blpop a b 0.01",
        "blpop a -1",
        "blpop a x",
        "blpop a 1e300",
        "rpush b 1 2 3",
        "blpop a b 0",
        "brpop a b 0",
        "blmove b c left right 0",
        "blmove b c left right 0.01",
        "blmove b c left up 0.01",
        "multi",
        "blpop a 0",
        "blmove b a left left 0",
        "exec",
        "set s 1",
        "blpop s 1",
        "blpop c s 1",
    ]);
}

#[test]
#[ignore = "needs a server"]
fn decimals_are_added_the_same() {
    same(&[
        "incrbyfloat n 0.1",
        "incrbyfloat n 0.2",
        "set n 10.50",
        "incrbyfloat n 0.1",
    ]);
}

#[test]
#[ignore = "needs a server"]
fn times_to_live_are_rounded_the_same() {
    let (real, fake) = (RealServer::start(), FakeValkey::start());
    let (mut real, mut fake) = (
        Client::connect(real.address),
        Client::connect(fake.address()),
    );
    for (time, expected) in [(10_900, ":11"), (10_300, ":10"), (60_000, ":60")] {
        for client in [&mut real, &mut fake] {
            client.run(&format!("psetex k {time} v"));
            assert_eq!(client.run("ttl k"), Reply::Line(expected.into()));
        }
    }
}

#[test]
#[ignore = "needs a server"]
fn valkey_9_commands_have_the_same_replies() {
    let real = RealServer::start();
    let info = Client::connect(real.address).run("info server");
    let Reply::Bulk(info) = info else {
        panic!("{info:?}")
    };
    if !info.contains("valkey_version:9") {
        return;
    }
    same(&[
        "set k v ifeq v",
        "set k v",
        "set k w ifeq v",
        "set k x ifeq v",
        "set k x ifeq w get",
        "set k x ifeq w get",
        "set k x ifeq w nx",
        "delifeq k w",
        "delifeq k x",
        "delifeq k x",
        "sadd s 1",
        "delifeq s x",
        "multi",
        "watch k",
        "exec",
        "multi",
        "multi",
        "exec",
        "set s x ifeq x",
    ]);
}
