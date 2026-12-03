# STEP-0683 — M25 v1 版本单一真源守卫

> status: implementation + local verification complete；不声明 v1.0 release GO
> phase: M25 · date: 2026-12-01 · evidence: source-level `verified`

## 1. Objective

收口 STATUS 2026-11-30 B3 更正登记的真实缺口：版本号只由构建时 `CARGO_PKG_VERSION` 注入，user-guide 两处硬编码 `0.1.0` 无派生关系，版本提升时可能漂移。陈旧二进制不再作为证据。

## 2. Context and evidence

- `Cargo.toml` `[workspace.package] version = "0.1.0"` 唯一权威源；`crates/sico-cli/src/lib.rs:89` 用 `env!("CARGO_PKG_VERSION")`。
- `docs/user-guide/README.md:3`、`docs/user-guide/INSTALLATION.md:3` 原硬编码 `0.1.0`。
- `tools/install-windows.ps1` 的门 `^sico\s+\S+$` 只检查格式，不检查具体版本。

## 3. Scope

只改两份 user-guide 的版本声明行并新增 `tools/validate-v1-version-single-source.ps1`。不改版本号、`Cargo.toml`、Rust 源码、安装器、冻结面。

## 4. Options and decision

- 选项 A：在文档继续硬编码并靠人工同步 —— 拒绝，正是缺口来源。
- 选项 B（采用）：文档去掉当前版本字面量，改为指向 workspace 清单与 `sico --version`，加机读锚点 `sico-version-single-source`；验证器从 `Cargo.toml` 解析权威版本并断言全链路派生关系，**不运行任何二进制**（避开陈旧工件）。

## 5. Plan

解析权威版本 → 去文档硬编码 → 写源级验证器 → 正向/反向验证 → docs 验证。

## 6. Changes

- `docs/user-guide/README.md:3`、`docs/user-guide/INSTALLATION.md:3`：移除硬编码 `0.1.0`，改为单一真源声明与锚点；历史标签 `v0.0.1` 保留。
- 新增 `tools/validate-v1-version-single-source.ps1`：断言 ① workspace 唯一 semver；② CLI 恰好一次 `env!("CARGO_PKG_VERSION")` 且无字面量版本；③ 两份文档锚点唯一、声明行含 `Cargo.toml` 与 `sico --version`、全文无权威版本字面量；④ 安装器门仍存在且兼容符号化版本串。

## 7. Validation

- `& ./tools/validate-v1-version-single-source.ps1` → `V1_VERSION_SINGLE_SOURCE_OK version=0.1.0 ... binary=not-required`，exit 0；父代理独立复跑确认。
- 反向测试：在临时副本重新注入 `` `0.1.0` `` → 验证器 exit 1（fail-closed）。
- `& ./tools/verify.ps1 -Scope docs` → `VERIFY_OK`（`validate-step-0124` + `git diff --check`）。

## 8. Metrics

文档 2 行改动，验证器 1 个；无需构建产物。无性能数据。

## 9. Risks and follow-ups

- 根 `README.md` 仍有 `0.1.0`，但 `tools/validate-step-0072.ps1:40` 已断言其与 workspace 相等，属有验证器证明情形。
- 仓库另有 67 份 md 含 `0.1.0`，多为冻结/治理文档或 WIT/ABI 契约版本，语义不同，未逐一收敛。
- 新验证器未挂入 `verify.ps1 -Scope docs`（避免改既有门），须显式调用或由流水线接入。
- M25 v1.0 发布门仍依赖 M24 GO；本步不翻转。

## 10. Audit links

STATUS 2026-11-30 B3 更正段；`Cargo.toml`；`crates/sico-cli/src/lib.rs:89`；`tools/install-windows.ps1`。
