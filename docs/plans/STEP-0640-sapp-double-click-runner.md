# STEP-0640: Sapp 双击运行器 —— 安装即关联、双击即跑

> - 状态: **片 0–3 已实现并验证（本机，未 commit/push、不翻门）**；STEP 号 `0640` 已按共享序列确认（最高现存文件 STEP-0639，handoff 无冲突）。执行记录见 [`docs/steps/STEP-0640`](../steps/STEP-0640-sapp-double-click-runner.md)。
> - 日期: 2026-11-20
> - 阶段: **M5 shell-flow closure**（M5 Desktop Host 的未真正达成子项；不属 M22，不属 `sico案例程序` 外部 PRJ 序列）
> - 关联: [`ADR-0004`](../adr/ADR-0004-desktop-host-identity-lifecycle-platform-v0.md)、[`STEP-0048`](../steps/STEP-0048-permission-records.md)、[`STEP-0051`](../steps/STEP-0051-windows-desktop-host-integration.md)、[`M5 计划`](../plans/M5-desktop-host.md)、[`RELEASING.md`](../development/RELEASING.md)
> - 触发: 本机实测发现 `.sapp` 文件关联已写入 HKCU，但 Explorer 双击实际发出的裸 `open "%1"` 因缺 `--store`/`--trusted-key`/`--runtime` 而失败（exit 2）

## 1. 问题

Desktop Host 的 `.sapp` 关联命令注册为：

```text
"sico-desktop-host.exe" open "%1"
```

但 `open` 子命令把 `--store`、`--trusted-key`、`--runtime` 设为**硬必需**参数。Explorer 双击只传 `open "%1"`，三者全缺，必然 exit 2。实测复现：

```text
$ sico-desktop-host.exe open hello-signed.sapp
error: the following required arguments were not provided:
  --store <DIRECTORY>  --trusted-key <PUBLIC_KEY_FILE>  --runtime <WASMTIME>
EXIT=2
```

结果：`.sapp` 关联看似建好，**双击却永远失败**。M5 出口门（`plans/M5` §5"能从 shell/open-with 运行受信 `.sapp`"）在 HEAD 上**不成立**。

**为何 STEP-0051 未拦住**：其集成测试的 `open` 一直带 `--runtime`/`--trusted-key`/`--store`，从未测 Explorer 实际发出的裸 `open "%1"`；且"Registry mutation was deliberately not performed by automated validation"（STEP-0051 §6）⇒ 关联命令形状未被自动化覆盖。

## 2. 目标 / 非目标

**目标**：干净 Windows 机器上，装一次 `sico-init`（或 host 包）后，双击受信 `.sapp` 即可运行，无需命令行参数。

**非目标**（沿用 ADR-0004 / STEP-0051 边界）：
- 不静默改系统默认应用（关联只 advertise Open With）；
- 不引入 production publisher identity / updater / 透明度服务（留 M7）；
- 不把 development trust 提升为 production identity；
- macOS/Linux 仍为 contract 级，本片不涉及。

## 3. 实现片（先写会失败的回归测试，再最小实现）

### 片 0 — 回归钉（先红）
- 新增 `sico-desktop-host` 测试：以**裸** `open <signed.sapp>`（无 `--store`/`--trusted-key`/`--runtime`）驱动 `run()`，断言不再 usage-exit 2，而是进入"解析默认 + prompt 或执行"路径。
- 该测试在改动前必红（当前 usage error exit 2），钉死本 bug 不回退。

### 片 1 — `open` 默认值（修功能缺陷）
- `--store` → 默认 `%LOCALAPPDATA%\sico\host-store`（显式参数/环境变量可覆盖）。
- `--runtime` → 默认走既有查找顺序：`SICO_WASMTIME` → SDK bundled Wasmtime → `PATH`；找不到才 typed 报错。与 `sico-app run` 的 Runtime 查找顺序对齐（`BUILD-RUN.md`）。
- `--trusted-key` → 改为可选；缺失时进入片 2 的 prompt 流程，**不默认放行**。

### 片 2 — 双击信任解析（核心设计：方案 B —— 权限对话框）
双击没有命令行 key，但 ADR-0004 要求每次 open 都验签。**采用方案 B**：双击未安装/未信任包时，复用 STEP-0048 的原生权限对话框（`native_permission_dialog`，`crates/sico-desktop-host/src/lib.rs:523`）与 `PermissionStore::prompt`，把实际 capability closure、app_id/version、**signer_fingerprint**、package_digest 展示给用户；用户显式"信任此 publisher 并运行"后才安装 + 执行。

- 复用件已存在：`native_permission_dialog`（Windows Forms）、`PermissionStore::prompt/resolve/apply`、`Deny/AllowOnce/AllowPersistent` 决策集（STEP-0048）。
- 双击 = 把 `open "%1"` 的包交给 `install_path` → 失败于"无信任 key"时**不报错退出**，而是走 prompt 流程：先校验包结构/签名可解析（拿到 signer_fingerprint），再弹框请用户裁决。
- 用户"信任"= 等价于一次性提供该 publisher 的 dev-key 信任（`AllowOnce`/`AllowPersistent`），落 ADR-0004 的 `AuthorizedPackage` 校验之后才执行。
- **关键不变量**：双击路径**不得**变成"无 key = 放行"的信任绕过。未签名包、签名不可解析包、用户拒绝 ⇒ typed 拒绝 + 无部分执行。trust 仍由签名验证确立，对话框只决定"是否把**已验证的**该 signer 纳入本地信任"，不是替代验签。
- **方案 B 特有风险（实现时确认）**：`native_permission_dialog` 是 Windows Forms，需 **STA 线程**（STEP-0051 §5 已有 `-STA` probe 先例）。要确认 `open "%1"` 这条 shell 触发路径的进程/线程模型能让对话框正常显示（shell 启动的进程默认可能非 STA）。

### 片 3 — 打包集成（装完即关联）
- 把 `sico-desktop-host.exe` + `.ico` 纳入 `sico-init` / SDK ZIP（当前 SDK 只含 `sico`/`sico-app`/LSP/AI tool/Wasmtime，`RELEASING.md`）。
- 安装器末尾执行 `association-apply`（写 HKCU，per-user，无需管理员），并确保 bundled Wasmtime 路径可被 host 默认解析（喂给片 1 的查找顺序）。
- 卸载时 `association-remove` + 清 store（`uninstall` 已清权限，需补关联清理）。

## 4. Exit test（可复现验收）

1. 干净机器装 `sico-init` → `HKCU\...\Sico.Sapp\shell\open\command` 存在且指向安装后的 exe；
2. 首次双击（等价 `exe open <signed.sapp>`，**无任何额外 flag**）未信任包 → 弹原生权限对话框（展示 app_id/version/**signer_fingerprint**/digest/capability closure）；用户显式"信任并运行" → guest 运行，`hello-desktop` 输出 `42`，exit 0；再次双击已信任 publisher 的包 → 不再弹框直接运行（`AllowPersistent`）；
3. 双击**未签名 / 签名不可解析 / 篡改**包 → 不弹框、typed 拒绝（对话框只裁决"是否信任**已验证的** signer"，不替代验签）；用户在对话框点拒绝 → 无执行、无部分安装、无信任绕过；
4. 卸载 → 关联与 store 清理干净；
5. `cargo clippy -p sico-desktop-host --all-targets -- -D warnings`、`cargo test -p sico-desktop-host` 全绿；片 0 的"裸 `open`"回归测试转绿。

## 5. 证据等级与门影响

- STEP 号 `0640` 为草案占位，开工时按共享序列顺取（核对 `docs/steps/README.md`、`handoff-m22.md`、并行 worktree 的 m24 轨占用，不预留）。
- 证据等级：Windows 为 `runtime-verified`（真实 shell 双击路径）；仅命令行模拟不升级为 runtime-verified。
- **门处理**：不新翻任何 M 门。本片闭合 M5 §5 一个未真正达成的 shell-flow 子项 ⇒ 在 [`m5-exit-audit`](../reports/m5-exit-audit.md) 加 **addendum**（原文保留、不重写），登记"Windows shell flow / 双击"子项由本 STEP 闭合后转 runtime-verified；`docs/STATUS.md` 同步一条 M5 诚实更正。

## 6. Owner 待确认

- STEP 号 `0640` 是否顺取（或按并行 worktree 占用顺延）。
- 片 3 触及 `sico-init` / `release-windows.ps1` 发布面 ⇒ 是否需要 owner 授权改动发布脚本（当前未授权 commit/push）。
