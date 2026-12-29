# fake-valkey

[English](../README.md) · [Español](README.es.md) · **Português** · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![crates.io downloads](https://img.shields.io/crates/d/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![docs.rs](https://img.shields.io/docsrs/fake-valkey?style=social&logo=docsdotrs)](https://docs.rs/fake-valkey)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/fake-valkey/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/fake-valkey/actions/workflows/ci.yml)

Um servidor Valkey e Redis em processo para testes, com um relógio que você
controla e sem dependências.

Ele escuta em uma porta local e fala o protocolo real, então seu código e sua
biblioteca cliente continuam como estão. Não há nada para instalar, e cada teste
pode ter seu próprio servidor.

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

## O que ele oferece

- **Mais de 120 comandos**: strings, hashes, listas, sets, sorted sets,
  expiração, transações com `WATCH`, publish e subscribe, e comandos
  bloqueantes. Veja a [lista](https://docs.rs/fake-valkey#commands).
- **Um relógio que você controla.** `advance` faz chaves expirarem e comandos
  bloqueados atingirem o timeout imediatamente.
- **Falhas sob demanda.** `fail_with` faz os comandos retornarem um erro, e
  `disconnect_clients` derruba as conexões, para você testar o que seu código
  faz nesses casos.
- **Qualquer cliente.** Ele suporta as versões 2 e 3 do protocolo, funciona com
  bibliotecas bloqueantes e assíncronas e não precisa de runtime.

## Quão fiel ele é

A suíte de testes envia dezenas de milhares de comandos aleatórios, válidos e
inválidos, a este servidor e a um real, e exige as mesmas respostas, incluindo
as mensagens de erro. Ela passa com Valkey 9.0 e Redis 8.0.

Um comando que não está disponível retorna um erro que informa isso. Ele nunca é
ignorado. A [documentação](https://docs.rs/fake-valkey#how-faithful-it-is) lista
as diferenças conhecidas.

## Use um servidor real se

- você precisar de streams, scripts (`EVAL`), funções, módulos ou modo cluster;
- quiser medir desempenho ou memória;
- estiver testando o comportamento do próprio servidor, como persistência ou
  eviction.

## Versão mínima de Rust suportada

Rust 1.88.

## Como contribuir

Relatos de bugs, ideias e pull requests são bem-vindos. Leia primeiro o
[CONTRIBUTING.md](../CONTRIBUTING.md) e use as
[Discussions](https://github.com/fernandodilland/fake-valkey/discussions) para
perguntas.

## Licença

O [fake-valkey](https://github.com/fernandodilland/fake-valkey) é distribuído
sob a [licença MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).

Inspirado no [miniredis](https://github.com/alicebob/miniredis) para Go. Este
projeto não é afiliado ao Valkey nem ao Redis.
