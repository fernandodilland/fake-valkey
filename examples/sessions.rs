//! Tests code that keeps sessions in Valkey, without installing it.
//!
//! ```sh
//! cargo run --example sessions
//! ```
use fake_valkey::FakeValkey;
use redis::{Commands, Connection, RedisResult};
use std::time::Duration;

/// The code to test. It knows nothing about the fake server.
fn user(connection: &mut Connection, session: &str) -> RedisResult<Option<String>> {
    connection.get(format!("session:{session}"))
}

fn main() -> RedisResult<()> {
    let server = FakeValkey::start();
    let mut connection = redis::Client::open(server.url())?.get_connection()?;

    let _: () = connection.set_ex("session:42", "ana", 1800)?;
    println!("now:                {:?}", user(&mut connection, "42")?);

    server.advance(Duration::from_secs(1800));
    println!("half an hour later: {:?}", user(&mut connection, "42")?);

    server.fail_with("LOADING the server is starting");
    println!("while it starts:    {:?}", user(&mut connection, "42"));
    Ok(())
}
