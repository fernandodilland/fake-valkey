# fake-valkey

[English](../README.md) · **Español** · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![crates.io downloads](https://img.shields.io/crates/d/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![docs.rs](https://img.shields.io/docsrs/fake-valkey?style=social&logo=docsdotrs)](https://docs.rs/fake-valkey)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/fake-valkey/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/fake-valkey/actions/workflows/ci.yml)

Un servidor de Valkey y Redis dentro del mismo proceso para pruebas, con un reloj
que tú controlas y sin dependencias.

Escucha en un puerto local y habla el protocolo real, así que tu código y tu
biblioteca cliente se quedan como están. No hay nada que instalar, y cada prueba
puede tener su propio servidor.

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

## Qué ofrece

- **Más de 120 comandos**: cadenas, hashes, listas, conjuntos, conjuntos
  ordenados, expiración, transacciones con `WATCH`, publicación y suscripción, y
  comandos bloqueantes. Consulta la [lista](https://docs.rs/fake-valkey#commands).
- **Un reloj que tú controlas.** `advance` hace que las llaves expiren y que los
  comandos bloqueados agoten su tiempo de espera de inmediato.
- **Fallas a pedido.** `fail_with` hace que los comandos devuelvan un error, y
  `disconnect_clients` corta las conexiones, para que puedas probar qué hace tu
  código en ese caso.
- **Cualquier cliente.** Soporta las versiones 2 y 3 del protocolo, funciona con
  bibliotecas bloqueantes y asíncronas, y no necesita runtime.

## Qué tan fiel es

La suite de pruebas envía decenas de miles de comandos aleatorios, válidos e
inválidos, a este servidor y a uno real, y exige las mismas respuestas, incluidos
los mensajes de error. Pasa con Valkey 9.0 y Redis 8.0.

Un comando que no está disponible devuelve un error que lo dice. Nunca se ignora.
La [documentación](https://docs.rs/fake-valkey#how-faithful-it-is) enumera las
diferencias conocidas.

## Mejor usa un servidor real si

- necesitas streams, scripts (`EVAL`), funciones, módulos o modo clúster;
- quieres medir el rendimiento o la memoria;
- estás probando el comportamiento del propio servidor, como la persistencia o el
  desalojo de llaves.

## Versión mínima de Rust

Rust 1.88.

## Cómo contribuir

Los reportes de errores, las ideas y los pull requests son bienvenidos. Primero
lee [CONTRIBUTING.md](../CONTRIBUTING.md), y usa
[Discussions](https://github.com/fernandodilland/fake-valkey/discussions) para las preguntas.

## Licencia

[fake-valkey](https://github.com/fernandodilland/fake-valkey) se publica bajo la [licencia MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).

Inspirado en [miniredis](https://github.com/alicebob/miniredis) para Go. Este
proyecto no tiene relación con Valkey ni con Redis.
