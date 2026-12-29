# fake-valkey

**English** · [Español](docs/README.es.md) · [Português](docs/README.pt-BR.md) · [Français](docs/README.fr.md) · [Deutsch](docs/README.de.md) · [日本語](docs/README.ja.md) · [简体中文](docs/README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](LICENSE)
[![crates.io version](https://img.shields.io/crates/v/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![crates.io downloads](https://img.shields.io/crates/d/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![docs.rs](https://img.shields.io/docsrs/fake-valkey?style=social&logo=docsdotrs)](https://docs.rs/fake-valkey)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/fake-valkey/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/fake-valkey/actions/workflows/ci.yml)

An in-process Valkey and Redis server for tests, with a clock you control and no
dependencies.

It listens on a local port and speaks the real protocol, so your code and your
client library stay as they are. There is nothing to install, and every test can
have its own server.

```sh
cargo add --dev fake-valkey
```

```rust
use fake_valkey::FakeValkey;
use redis::Commands;
use std::time::Duration;

fn main() -> Result<(), redis::RedisError> {
    let server = FakeValkey::start();
    let client = redis::Client::open(server.url())?;
    let mut connection = client.get_connection()?;

    let _: () = connection.set_ex("session", "ana", 3600)?;
    server.advance(Duration::from_secs(3600)); // no need to wait for an hour

    let session: Option<String> = connection.get("session")?;
    assert_eq!(session, None);
    Ok(())
}
```

## What it offers

- **More than 120 commands**: strings, hashes, lists, sets, sorted sets,
  expiry, transactions with `WATCH`, publish and subscribe, and blocking
  commands. See the [list](https://docs.rs/fake-valkey#commands).
- **A clock you control.** `advance` makes keys expire and blocked commands time
  out at once.
- **Failures on demand.** `fail_with` makes commands return an error, and
  `disconnect_clients` cuts the connections, so you can test what your code does
  then.
- **Any client.** It supports versions 2 and 3 of the protocol, works with
  blocking and asynchronous libraries, and needs no runtime.

## How faithful it is

The test suite sends tens of thousands of random commands, valid and invalid, to
this server and to a real one, and requires the same replies, including the error
messages. It passes with Valkey 9.0 and Redis 8.0.

A command that is not available returns an error that says so. It is never
ignored. The [documentation](https://docs.rs/fake-valkey#how-faithful-it-is)
lists the known differences.

## Use a real server instead if

- you need streams, scripts (`EVAL`), functions, modules or cluster mode;
- you want to measure performance or memory;
- you are testing the server's own behavior, such as persistence or eviction.

## Minimum supported Rust version

Rust 1.88.

## Contributing

Bug reports, ideas and pull requests are welcome. Read
[CONTRIBUTING.md](CONTRIBUTING.md) first, and use
[Discussions](https://github.com/fernandodilland/fake-valkey/discussions) for questions.

## License

[fake-valkey](https://github.com/fernandodilland/fake-valkey) is released under the [MIT license](LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).

Inspired by [miniredis](https://github.com/alicebob/miniredis) for Go. This
project is not affiliated with Valkey or Redis.
