# fake-valkey

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · **Français** · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![crates.io downloads](https://img.shields.io/crates/d/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![docs.rs](https://img.shields.io/docsrs/fake-valkey?style=social&logo=docsdotrs)](https://docs.rs/fake-valkey)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/fake-valkey/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/fake-valkey/actions/workflows/ci.yml)

Un serveur Valkey et Redis intégré au processus pour les tests, avec une horloge
que vous contrôlez et aucune dépendance.

Il écoute sur un port local et parle le véritable protocole, de sorte que votre
code et votre bibliothèque cliente restent tels quels. Il n'y a rien à installer,
et chaque test peut avoir son propre serveur.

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

## Ce qu'il propose

- **Plus de 120 commandes** : chaînes, hachages, listes, ensembles, ensembles
  triés, expiration, transactions avec `WATCH`, publication et abonnement, et
  commandes bloquantes. Consultez la
  [liste](https://docs.rs/fake-valkey#commands).
- **Une horloge que vous contrôlez.** `advance` fait immédiatement expirer les
  clés et atteindre leur délai aux commandes bloquées.
- **Des pannes à la demande.** `fail_with` fait renvoyer une erreur aux
  commandes, et `disconnect_clients` coupe les connexions, afin que vous puissiez
  tester ce que fait alors votre code.
- **N'importe quel client.** Il prend en charge les versions 2 et 3 du protocole,
  fonctionne avec des bibliothèques bloquantes et asynchrones, et ne nécessite
  aucun runtime.

## À quel point il est fidèle

La suite de tests envoie des dizaines de milliers de commandes aléatoires,
valides et invalides, à ce serveur et à un serveur réel, et exige les mêmes
réponses, messages d'erreur compris. Elle réussit avec Valkey 9.0 et Redis 8.0.

Une commande qui n'est pas disponible renvoie une erreur qui le signale. Elle
n'est jamais ignorée. La
[documentation](https://docs.rs/fake-valkey#how-faithful-it-is) énumère les
différences connues.

## Utilisez plutôt un serveur réel si

- vous avez besoin des streams, des scripts (`EVAL`), des fonctions, des modules
  ou du mode cluster ;
- vous voulez mesurer les performances ou la mémoire ;
- vous testez le comportement du serveur lui-même, comme la persistance ou
  l'éviction.

## Version minimale de Rust prise en charge

Rust 1.88.

## Contribuer

Les signalements de bugs, les idées et les pull requests sont les bienvenus.
Lisez d'abord [CONTRIBUTING.md](../CONTRIBUTING.md), et utilisez les
[Discussions](https://github.com/fernandodilland/fake-valkey/discussions) pour
vos questions.

## Licence

[fake-valkey](https://github.com/fernandodilland/fake-valkey) est distribué sous
la [licence MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).

Inspiré de [miniredis](https://github.com/alicebob/miniredis) pour Go. Ce projet
n'est pas affilié à Valkey ni à Redis.
