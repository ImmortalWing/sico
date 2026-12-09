# STEP-0707 — M25 门 3 / 门 6 实测：可复现构建、回归与环境阻塞

日期：2026-12-03/04。承接 [STEP-0706](./STEP-0706-m25-owner-decisions-o1-o6.md) 的 O4 授权；本片只记录实测，不把未闭合门写成 GO。

## 1. 门 3：两次独立 clean 构建

- 命令（每次前先 `cargo clean`）：`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-gnu cargo build --manifest-path Cargo.toml --release -p sico-cli -p sico-app-cli`，产物 `target/release/sico.exe`、`target/release/sico-app.exe`。
- **失败实测（不粉饰）**：未固定 epoch 的三次 clean 构建哈希两两不同（A `1102d901…` / `bb9db4dc…`，B `af85a2d4…` / `14ba79a2…`，C `85e0295f…` / `fe8b8ae1…`）。根因是 PE COFF 头时间戳 = 构建时刻（实测 C 构建 `1796344782`）。
- **修复**：在 [`.cargo/config.toml`](../../.cargo/config.toml) 增加 `[env] SOURCE_DATE_EPOCH = "1700000000"`，使所有构建在无手工导出的情况下固定时间戳。
- **通过实测**：`SOURCE_DATE_EPOCH=1700000000` 下两次全 clean 构建逐字节相同（`sico.exe` `3afed5a7aba3317eed1dc5a371aeefb9ed73163360e0901bb75bcdd0160f6234`、`sico-app.exe` `0a76af39f751b9fee3301ef170e10c4a970ee7f82dce674064b614868c3c2089`）；仅在 `.cargo/config.toml` 设置后重跑，哈希与上述完全一致。
- 结论：门 3 的「两次独立 clean 构建 byte-identical」子项 **GO**，前提是固定 epoch（已固化到仓库配置）。

## 2. 门 3：干净 Windows 主机（O4）

- 实测 `Containers-DisposableClientVM` 由 `Disabled` 启用为 `Enabled`，`RestartNeeded = True`；使用 `Enable-WindowsOptionalFeature -NoRestart`，**未自动重启**。
- 沙箱内 D1–D3（安装 / 升级 / 卸载）尚未执行 ⇒ 门 3 的干净主机子项 **仍 NO-GO**，v1.0 release 不得判 GO。

## 3. 门 6：回归

- `verify.ps1 -Scope docs` / `-Scope match` 均 `VERIFY_OK`。
- **根 workspace `-Scope core` 失败**：`cargo fmt --check` PASS，`cargo clippy` exit 101。根因不是源码，而是环境缺少 C 编译器：`ring v0.17.14` 的 build script 报 `failed to find tool "gcc.exe"`；本机 `gcc.exe` 与 `cl.exe` 均不存在（实测）。这属于 `BLOCKED-EXTERNAL`（安装 MinGW/MSVC 需 owner 明确授权），不得改断言或跳过依赖来制造绿。
- `verify.ps1 -Scope runner` 全量启动后 37 分钟仍未结束（其中包含约 2 小时的 M22 账本全量测量），已停止；改为有界命令 `cargo test --manifest-path runner/sico-runner/Cargo.toml --workspace --all-targets -- --skip` 三个重型测试，结果见 §5 回填。
- `selfhost_compiler` 有界套件（STEP-0705）：**312 passed / 0 failed / 17 ignored**。

## 4. 证据等级

全部为 `internal-fixture`（本机实测哈希与命令输出）；沙箱干净主机未执行，不声称 `clean-room-consumer`，更不声称 `production`。

## 5. 收口数据

- runner 有界命令 `cargo test --manifest-path runner/sico-runner/Cargo.toml --workspace --all-targets -- --skip` 三个重型：首轮唯一红项 `selfhost_formatter::sico_formatter_matches_rust_on_every_accepted_source_and_is_idempotent`（`bit-ops-bitboard.sico`），已由 [STEP-0708](./STEP-0708-guest-formatter-block-indentation.md) 修复，formatter 单测 1/0。
- 复跑后唯一红项为 `selfhost_local_bounds::selfhost_link_unit_stays_inside_ir_verifier_limits`：`parser.scalar_ir` 252 locals，守卫要求 ≤248。**归因实证**：把 `selfhost/parser.sico` 临时换回 HEAD 原文重跑同一测试，仍是 252 locals 且同样失败 ⇒ **该红项在 HEAD 即存在，不是本轮 STEP-0704/0705/0708 引入**；未放宽守卫、未改测试。该守卫的 floor 8 是 STEP-0343 的未闭合债务，需另立 STEP 重构 `scalar_ir` 回收 4 个 local。
- 因此 `-Scope runner` 严格口径仍 **NO-GO**；`selfhost_compiler` 有界套件 312/0（STEP-0705，跳过三个重型）。
- 门 6 未闭合：根 workspace clippy 受缺 `gcc.exe` 阻塞，runner 有界回归有预存红项 `selfhost_local_bounds`；不得声称「一条命令 M0–M24 全绿」。
