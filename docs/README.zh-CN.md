# fake-valkey

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · **简体中文**

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![crates.io downloads](https://img.shields.io/crates/d/fake-valkey?style=social&logo=rust)](https://crates.io/crates/fake-valkey)
[![docs.rs](https://img.shields.io/docsrs/fake-valkey?style=social&logo=docsdotrs)](https://docs.rs/fake-valkey)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/fake-valkey/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/fake-valkey/actions/workflows/ci.yml)

一个用于测试的进程内 Valkey 和 Redis 服务器，带有由你控制的时钟，没有任何依赖。

它监听本地端口并使用真实的协议，因此你的代码和客户端库都无需改动。不需要安装任何东西，每个测试都可以拥有自己的服务器。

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

## 它提供什么

- **超过 120 个命令**：字符串、哈希、列表、集合、有序集合、过期、带 `WATCH` 的事务、发布与订阅，以及阻塞命令。参见[命令列表](https://docs.rs/fake-valkey#commands)。
- **由你控制的时钟**。`advance` 让键立即过期，让阻塞中的命令立即超时。
- **按需制造故障**。`fail_with` 让命令返回错误，`disconnect_clients` 切断连接，这样你就能测试代码在这些情况下的行为。
- **任意客户端**。它支持协议的版本 2 和版本 3，可配合阻塞式和异步库使用，并且不需要运行时。

## 它的还原度如何

测试套件向本服务器和一个真实服务器发送数以万计的随机命令（有效的和无效的都有），并要求两者的回复相同，包括错误消息。在 Valkey 9.0 和 Redis 8.0 上均通过。

不支持的命令会返回一个说明此情况的错误，绝不会被忽略。[文档](https://docs.rs/fake-valkey#how-faithful-it-is)列出了已知的差异。

## 以下情况请改用真实服务器

- 你需要流、脚本（`EVAL`）、函数、模块或集群模式；
- 你想测量性能或内存；
- 你要测试服务器自身的行为，例如持久化或键淘汰。

## 最低支持的 Rust 版本

Rust 1.88。

## 参与贡献

欢迎提交 bug 报告、想法和 pull request。请先阅读 [CONTRIBUTING.md](../CONTRIBUTING.md)，有问题请到 [Discussions](https://github.com/fernandodilland/fake-valkey/discussions) 提问。

## 许可证

[fake-valkey](https://github.com/fernandodilland/fake-valkey) 基于 [MIT 许可证](../LICENSE)发布。Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland)。

灵感来自 Go 语言的 [miniredis](https://github.com/alicebob/miniredis)。本项目与 Valkey 或 Redis 没有任何关联。
