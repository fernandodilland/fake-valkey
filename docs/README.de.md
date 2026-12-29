# fake-valkey

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · **Deutsch** · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![crates.io downloads](https://img.shields.io/crates/d/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![docs.rs](https://img.shields.io/docsrs/fake-valkey?style=social&logo=docsdotrs)](https://docs.rs/fake-valkey)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/fake-valkey/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/fake-valkey/actions/workflows/ci.yml)

Ein In-Process-Server für Valkey und Redis für Tests, mit einer Uhr, die du
steuerst, und ohne Abhängigkeiten.

Er lauscht auf einem lokalen Port und spricht das echte Protokoll, sodass dein
Code und deine Client-Bibliothek bleiben, wie sie sind. Es gibt nichts zu
installieren, und jeder Test kann seinen eigenen Server haben.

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

## Was es bietet

- **Mehr als 120 Befehle**: Strings, Hashes, Listen, Sets, Sorted Sets, Ablauf,
  Transaktionen mit `WATCH`, Publish und Subscribe sowie blockierende Befehle.
  Siehe die [Liste](https://docs.rs/fake-valkey#commands).
- **Eine Uhr, die du steuerst.** `advance` lässt Schlüssel sofort ablaufen und
  blockierte Befehle sofort in den Timeout laufen.
- **Fehler auf Abruf.** `fail_with` lässt Befehle einen Fehler zurückgeben, und
  `disconnect_clients` trennt die Verbindungen, sodass du testen kannst, was dein
  Code dann tut.
- **Jeder Client.** Er unterstützt die Versionen 2 und 3 des Protokolls,
  funktioniert mit blockierenden und asynchronen Bibliotheken und braucht keine
  Runtime.

## Wie originalgetreu er ist

Die Testsuite schickt Zehntausende zufälliger Befehle, gültige und ungültige, an
diesen Server und an einen echten und verlangt dieselben Antworten,
einschließlich der Fehlermeldungen. Sie läuft mit Valkey 9.0 und Redis 8.0 durch.

Ein Befehl, der nicht verfügbar ist, gibt einen Fehler zurück, der das sagt. Er
wird nie ignoriert. Die
[Dokumentation](https://docs.rs/fake-valkey#how-faithful-it-is) listet die
bekannten Unterschiede auf.

## Nimm stattdessen einen echten Server, wenn

- du Streams, Skripte (`EVAL`), Functions, Module oder den Cluster-Modus
  brauchst;
- du Performance oder Speicherverbrauch messen willst;
- du das Verhalten des Servers selbst testest, etwa Persistenz oder Eviction.

## Minimal unterstützte Rust-Version

Rust 1.88.

## Mitwirken

Fehlerberichte, Ideen und Pull Requests sind willkommen. Lies zuerst
[CONTRIBUTING.md](../CONTRIBUTING.md) und nutze die
[Discussions](https://github.com/fernandodilland/fake-valkey/discussions) für
Fragen.

## Lizenz

[fake-valkey](https://github.com/fernandodilland/fake-valkey) wird unter der
[MIT-Lizenz](../LICENSE) veröffentlicht.
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).

Inspiriert von [miniredis](https://github.com/alicebob/miniredis) für Go. Dieses
Projekt steht in keiner Verbindung zu Valkey oder Redis.
