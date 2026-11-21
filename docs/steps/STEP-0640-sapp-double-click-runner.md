# STEP-0640: Sapp double-click runner (shell-open defaults + pre-install trust + packaging)

> - status: complete (slices 0–3)
> - phase: M5 Desktop Host
> - started: 2026-11-20
> - completed: 2026-11-20
> - owners: autonomous-agent
> - plan: [`docs/plans/STEP-0640-sapp-double-click-runner.md`](../plans/STEP-0640-sapp-double-click-runner.md)
> - adr: [`ADR-0004` addendum](../adr/ADR-0004-desktop-host-identity-lifecycle-platform-v0.md)

## 1. Objective

让安装后的 `.sapp` 通过 Explorer 双击真正运行：修复双击路径的 fatal 缺陷，补齐安装前信任对话框（方案 B），并把 Desktop Host 纳入 SDK 打包与安装/卸载的关联接线。

## 2. Root cause (measured)

`.sapp` 关联注册的打开命令是裸 `sico-desktop-host.exe open "%1"`，但 `open` 子命令把 `--store`/`--trusted-key`/`--runtime` 设为**硬必需** ⇒ Explorer 双击（只传 `open "%1"`）必然 clap usage error **exit 2**。关联看似建好、双击永远失败 ⇒ M5 出口门「能从 shell/open-with 运行受信 `.sapp`」在 HEAD 不成立。

STEP-0051 未拦住的原因：其集成测试的 `open` 一直带全 `--runtime`/`--trusted-key`/`--store`、从未测裸 `open "%1"`，且「Registry mutation was deliberately not performed by automated validation」（STEP-0051 §6）⇒ 关联命令形状未被自动化覆盖。

## 3. Slices

- **片 0（先红回归钉）**：`bare_open_without_flags_does_not_usage_exit`——改动前红于 usage exit 2，钉死本 bug 不回退。刻意不设 `SICO_WASMTIME`，使其停在 typed「no Wasmtime runtime found」错误（不 spawn wasmtime、headless）。断言：无 "required arguments were not provided"、status==EXIT_ERROR、error 含 "no Wasmtime runtime found"。
- **片 1（`open` 默认值）**：`--store`/`--trusted-key`/`--runtime` 全改可选。`resolve_store`（显式 > `SICO_HOST_STORE` > `%LOCALAPPDATA%\Sico\host-store`）、`resolve_runtime`（显式 > `SICO_WASMTIME` > **exe 相对** `../runtime/wasmtime.exe`（SDK 布局）与 `bin/wasmtime.exe` > `%LOCALAPPDATA%\Programs\Sico\{runtime,bin}\wasmtime.exe` > typed 拒）、`default_host_store`（windows / non-windows）。
- **片 2（方案 B 安装前信任对话框）**：`resolve_trust`——无 `--trusted-key` 时 `verify_trusted(bytes, AllowUnsignedDevelopment)`，`TrustStatus::Development{public_key}` ⇒ `pre_install_prompt`（app_id/version/signer_fingerprint/package_digest/capability_fingerprint/capabilities）复用既有 `native_permission_dialog`。不变量：对话框只裁决「是否信任**已验证的**签名者」、绝不绕过签名校验；未签名/畸形包 typed 拒且**不弹框**；deny ⇒ typed 拒、零安装零部分状态；accept ⇒ 注入公钥进受信集、照常走全部门。`--permission` flag 可旁路对话框供测试/自动化。
- **片 3（打包集成）**：`sico-desktop-host.exe` + `.ico` 纳入 `release-windows.ps1` SDK payload（`bin/`）；`install-windows.ps1` 安装末尾跑 `association-apply`、卸载跑 `association-remove`（均 HKCU per-user、无 admin；**best-effort warn 不 fail**，编译器安装永不因关联写入受阻而回退）。

## 4. Changes

- `crates/sico-desktop-host/src/lib.rs`：`open` 三 flag 可选 + `resolve_store`/`resolve_runtime`/`resolve_trust`/`pre_install_prompt`；`resolve_runtime` 片 3 补 exe-相对与 SDK `runtime\` 布局（对齐 `install-windows.ps1` 实测 `runtime/wasmtime.exe`）。
- `crates/sico-desktop-host/tests/windows_host.rs`：片 0 回归钉。
- `tools/release-windows.ps1`：release build 增 `-p sico-desktop-host`；`binaryNames` 增 host exe；拷 `.ico` 到 `sdk-payload/bin/`。
- `tools/install-windows.ps1`：安装末 `association-apply`、卸载 `association-remove`（best-effort warn）。
- `docs/adr/ADR-0004-*.md`：addendum 登记方案 B pre-install prompt（新 prompt 形态 + 不变量）。
- `docs/reports/m5-exit-audit.md`：addendum 登记 shell-flow 子项闭合（不重写 GO 裁决）。

## 5. Validation

平台：Windows x64，本机 MSVC，`cargo` 1.98.0-x86_64-pc-windows-gnu。

```text
cargo clippy --locked --offline -p sico-desktop-host --all-targets -- -D warnings   -> exit 0
SICO_TEST_WASMTIME=<wasmtime-46.0.1> cargo test -p sico-desktop-host --test windows_host
  -> 4 passed; 0 failed; 0 ignored (集成测试真实执行 58s，非 skip)
SDK 布局端到端: target/tmp/sdk-layout/{bin/host.exe,bin/host.ico,runtime/wasmtime.exe}
  host open hello-signed.sapp --permission allow-persistent (零 flag, 仅 SICO_HOST_STORE)
  -> 输出 42, exit 0   (runtime 经 exe-相对 ../runtime/wasmtime.exe 解析)
association-plan --executable <installed>/bin/sico-desktop-host.exe
  -> HKCU .sapp OpenWithProgids + Sico.Sapp + DefaultIcon(bin/...ico) + shell/open/command("<exe>" open "%1")
PowerShell Parser::ParseFile -> install-windows.ps1 / release-windows.ps1 PARSE_OK
```

## 6. Honest gaps / residual

- **真实 Explorer GUI 双击未在真实桌面 shell 下实测**：`native_permission_dialog` 已 `-STA` spawn，但端到端 GUI 双击（真实 shell spawn 的 WinForms 进程）属真实桌面验证通道；测试用 `--permission` 旁路故对话框本身未被自动化覆盖（循 STEP-0051「不自动改注册表」纪律）。association 在打包验证（`package-windows-installer.ps1`）里会随真实 install/uninstall 自清，但未做独立 association 断言。
- **片 3 未跑完整 `release-windows.ps1`**（触发布全面、需 release 构建全工具链 + IExpress + 真实 install/uninstall）；本片只验证了脚本 parse + 单包构建 + SDK 布局端到端等价路径。完整 release 出包属发布流程。
- **allow-once 语义** = 该次会话注入信任、不持久 ⇒ 下次双击重新弹框（持久信任需 allow-persistent 或显式 `--trusted-key`）。
- 未翻任何 M 门（闭合的是 M5 一个未真正达成的 shell-flow 子项）；production publisher identity 仍属 M7。
- **未 commit/push；仅 internal-fixture 证据。**
