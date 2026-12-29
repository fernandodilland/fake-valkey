//! What tests of applications rely on.
mod support;

use fake_valkey::FakeValkey;
use redis::{AsyncCommands, Commands};
use std::{
    io::Write,
    thread,
    time::{Duration, Instant},
};
use support::{Client, Reply, array, bulk, line};

fn start() -> (FakeValkey, Client) {
    let server = FakeValkey::start();
    let client = Client::connect(server.address());
    (server, client)
}

#[test]
fn time_passes_when_told() {
    let (server, mut client) = start();
    client.run("set a 1 ex 60");
    client.run("set b 1");
    server.advance(Duration::from_secs(59));
    assert_eq!(client.run("get a"), bulk("1"));
    server.advance(Duration::from_secs(1));
    assert_eq!(
        client.run("mget a b"),
        Reply::Many('*', vec![line("$-1"), bulk("1")])
    );
    assert_eq!(client.run("dbsize"), line(":1"));
    server.advance(Duration::MAX);
    assert_eq!(client.run("get b"), bulk("1"));
}

#[test]
fn a_watched_key_that_expires_cancels_the_transaction() {
    let (server, mut client) = start();
    client.run("set a 1 ex 60");
    client.run("watch a");
    server.advance(Duration::from_secs(60));
    client.run("multi");
    client.run("ping");
    assert_eq!(client.run("exec"), line("*-1"));
}

#[test]
fn waiting_clients_get_what_others_add() {
    let (server, mut client) = start();
    let address = server.address();
    let waiting = thread::spawn(move || Client::connect(address).run("blpop l 0"));
    thread::sleep(Duration::from_millis(50));
    client.run("rpush l x");
    assert_eq!(waiting.join().unwrap(), array(&["l", "x"]));
}

#[test]
fn waiting_ends_when_the_clock_is_moved() {
    let (server, mut client) = start();
    let start = Instant::now();
    client.send(&["blpop", "l", "3600"]);
    thread::sleep(Duration::from_millis(50));
    server.advance(Duration::from_secs(3600));
    assert_eq!(client.receive(), line("*-1"));
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn clients_that_left_do_not_take_elements() {
    let (server, mut client) = start();
    let mut gone = Client::connect(server.address());
    gone.send(&["blpop", "l", "0"]);
    thread::sleep(Duration::from_millis(50));
    drop(gone);
    thread::sleep(Duration::from_millis(100));
    client.run("rpush l x");
    thread::sleep(Duration::from_millis(50));
    assert_eq!(client.run("llen l"), line(":1"));
}

#[test]
fn messages_reach_subscribers() {
    let (server, mut client) = start();
    let mut other = Client::connect(server.address());
    client.run("subscribe news");
    client.run("psubscribe n*");
    assert_eq!(other.run("publish news hi"), line(":2"));
    assert_eq!(client.receive(), array(&["message", "news", "hi"]));
    assert_eq!(client.receive(), array(&["pmessage", "n*", "news", "hi"]));
    assert_eq!(other.run("publish other hi"), line(":0"));
    drop(client);
    thread::sleep(Duration::from_millis(100));
    assert_eq!(other.run("publish news hi"), line(":0"));
}

#[test]
fn a_slow_subscriber_does_not_stop_the_others() {
    let (server, mut client) = start();
    let mut slow = Client::connect(server.address());
    slow.run("subscribe news");
    let message = "x".repeat(100_000);
    for _ in 0..200 {
        client.run(&format!("publish news {message}"));
    }
    for _ in 0..200 {
        assert_eq!(slow.receive(), array(&["message", "news", &message]));
    }
}

#[test]
fn failures_can_be_simulated() {
    let (server, mut client) = start();
    server.fail_with("LOADING wait");
    assert_eq!(client.run("get a"), line("-LOADING wait"));
    assert!(
        redis::Client::open(server.url())
            .unwrap()
            .get_connection()
            .is_ok()
    );
    server.recover();
    assert_eq!(client.run("get a"), line("$-1"));
    server.disconnect_clients();
    assert!(client.is_closed());
    assert_eq!(Client::connect(server.address()).run("ping"), line("+PONG"));
}

#[test]
fn dropping_it_closes_everything() {
    let (server, mut client) = start();
    let address = server.address();
    client.send(&["blpop", "l", "0"]);
    thread::sleep(Duration::from_millis(50));
    drop(server);
    assert!(client.is_closed());
    assert!(std::net::TcpStream::connect(address).is_err());
}

#[test]
fn servers_are_independent() {
    let (_a, mut a) = start();
    let (_b, mut b) = start();
    a.run("set k v");
    assert_eq!(b.run("dbsize"), line(":0"));
}

#[test]
fn scans_return_everything_that_stays() {
    let (_server, mut client) = start();
    for i in 0..500 {
        client.run(&format!("set stays:{i} 1"));
        client.run(&format!("set goes:{i} 1"));
    }
    let (mut cursor, mut found, mut pages) = ("0".to_owned(), Vec::new(), 0);
    loop {
        let reply = client.run(&format!("scan {cursor} count 7 match stays:*"));
        let Reply::Many(_, reply) = reply else {
            panic!("{reply:?}")
        };
        let [Reply::Bulk(next), Reply::Many(_, keys)] = &reply[..] else {
            panic!("{reply:?}")
        };
        found.extend(keys.clone());
        client.run(&format!("del goes:{pages}"));
        client.run(&format!("set new:{pages} 1"));
        pages += 1;
        cursor.clone_from(next);
        if cursor == "0" {
            break;
        }
    }
    found.sort();
    found.dedup();
    assert_eq!(found.len(), 500);
    assert!(pages > 100, "{pages}");
}

#[test]
fn what_is_missing_says_so() {
    let (_server, mut client) = start();
    let reply = client.run("xadd s * a b");
    let Reply::Line(text) = &reply else {
        panic!("{reply:?}")
    };
    assert!(text.starts_with("-ERR unknown command 'xadd'") && text.contains("fake-valkey"));
    client.run("multi");
    client.run("eval x 0");
    assert!(matches!(client.run("exec"), Reply::Line(e) if e.starts_with("-EXECABORT")));
}

#[test]
fn it_survives_whatever_it_receives() {
    let server = FakeValkey::start();
    let mut client = Client::connect(server.address());
    client
        .0
        .get_mut()
        .write_all(b"PING\r\n\r\n  set  a 1 \r\n*0\r\nget a\n")
        .unwrap();
    assert_eq!(
        [(); 3].map(|()| client.receive()),
        [line("+PONG"), line("+OK"), bulk("1")]
    );
    for bad in [
        &b"*x\r\n"[..],
        b"*1\r\n+1\r\n",
        b"*1\r\n$-5\r\n",
        b"*99999999\r\n",
    ] {
        let mut client = Client::connect(server.address());
        client.0.get_mut().write_all(bad).unwrap();
        let reply = client.receive();
        assert!(
            matches!(&reply, Reply::Line(e) if e.starts_with("-ERR Protocol error")),
            "{reply:?}"
        );
        assert!(client.is_closed());
    }
    assert_eq!(client.run("quit"), line("+OK"));
    assert!(client.is_closed());
}

#[test]
fn blocking_client_library() -> redis::RedisResult<()> {
    let server = FakeValkey::start();
    let mut connection = redis::Client::open(server.url())?.get_connection()?;
    let (n, values): (i64, Vec<i64>) = redis::pipe()
        .atomic()
        .incr("n", 5)
        .rpush("l", &[1, 2, 3])
        .ignore()
        .lrange("l", 0, -1)
        .query(&mut connection)?;
    assert_eq!((n, values), (5, vec![1, 2, 3]));
    let keys: Vec<String> = connection.scan()?.collect::<Result<_, _>>()?;
    assert_eq!(keys.len(), 2);
    let mut subscriber = redis::Client::open(server.url())?.get_connection()?;
    let mut subscriber = subscriber.as_pubsub();
    subscriber.subscribe("news")?;
    let _: () = connection.publish("news", "hi")?;
    assert_eq!(subscriber.get_message()?.get_payload::<String>()?, "hi");
    Ok(())
}

#[tokio::test]
async fn asynchronous_client_library() -> redis::RedisResult<()> {
    let server = FakeValkey::start();
    let url = format!("{}/3?protocol=resp3", server.url());
    let client = redis::Client::open(url)?;
    let mut connection = client.get_multiplexed_async_connection().await?;
    let _: () = connection
        .zadd_multiple("z", &[(1.5, "a"), (1.0, "b")])
        .await?;
    let scores: Vec<(String, f64)> = connection.zrange_withscores("z", 0, -1).await?;
    assert_eq!(scores, [("b".into(), 1.0), ("a".into(), 1.5)]);
    assert_eq!(Client::connect(server.address()).run("dbsize"), line(":0"));
    Ok(())
}
