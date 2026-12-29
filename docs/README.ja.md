# fake-valkey

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · **日本語** · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![crates.io downloads](https://img.shields.io/crates/d/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![docs.rs](https://img.shields.io/docsrs/fake-valkey?style=social&logo=docsdotrs)](https://docs.rs/fake-valkey)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/fake-valkey/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/fake-valkey/actions/workflows/ci.yml)

テスト向けのインプロセス Valkey / Redis サーバーです。時計を自由に制御でき、依存クレートはありません。

ローカルポートで待ち受けて実際のプロトコルで通信するため、コードもクライアントライブラリも変更する必要はありません。インストールするものはなく、テストごとに専用のサーバーを用意できます。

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

## 提供する機能

- **120 を超えるコマンド**: 文字列、ハッシュ、リスト、セット、ソート済みセット、有効期限、`WATCH` を使ったトランザクション、パブリッシュとサブスクライブ、ブロッキングコマンドに対応します。[一覧](https://docs.rs/fake-valkey#commands)を参照してください。
- **制御できる時計。** `advance` を使うと、キーの期限切れやブロック中のコマンドのタイムアウトを即座に発生させられます。
- **任意のタイミングで起こせる障害。** `fail_with` はコマンドにエラーを返させ、`disconnect_clients` は接続を切断します。そのときのコードの動作をテストできます。
- **任意のクライアント。** プロトコルのバージョン 2 と 3 に対応し、ブロッキングと非同期のどちらのライブラリでも動作し、ランタイムは必要ありません。

## 再現の忠実度

テストスイートでは、有効なものと無効なものを含む数万のランダムなコマンドをこのサーバーと実際のサーバーに送り、エラーメッセージを含めて同じ応答が返ることを必須条件としています。Valkey 9.0 と Redis 8.0 でこのテストに合格しています。

利用できないコマンドには、その旨を示すエラーを返します。黙って無視することはありません。既知の相違点は[ドキュメント](https://docs.rs/fake-valkey#how-faithful-it-is)に記載しています。

## 次の場合は実際のサーバーを使ってください

- ストリーム、スクリプト (`EVAL`)、関数、モジュール、クラスターモードが必要な場合。
- パフォーマンスやメモリを計測したい場合。
- 永続化やエビクションなど、サーバー自体の動作をテストする場合。

## サポートする最小の Rust バージョン

Rust 1.88 です。

## コントリビューション

バグ報告、アイデア、プルリクエストを歓迎します。まず [CONTRIBUTING.md](../CONTRIBUTING.md) をお読みください。質問には [Discussions](https://github.com/fernandodilland/fake-valkey/discussions) をご利用ください。

## ライセンス

[fake-valkey](https://github.com/fernandodilland/fake-valkey) は [MIT ライセンス](../LICENSE)の下で公開されています。Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).

Go 向けの [miniredis](https://github.com/alicebob/miniredis) に着想を得ています。このプロジェクトは Valkey および Redis とは提携していません。
