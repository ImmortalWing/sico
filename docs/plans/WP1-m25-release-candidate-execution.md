# WP1：M25 候选工程

> 状态：编排已实现；正式候选证据未完成。规范真源为 `strategy-review-replan-v1.md`、`M25-release-v1-completion.md` 和 `release-gate-contract-v1.json`。

## 目标与边界

生成一个候选 SHA 可追踪、五 scope 可复核、产物可复现的 unsigned v1.0 RC。dirty 调试产物保持 `publishable=false`；不隐式提交、打标签、发布或把延期项判成 GO。

## 已实现

- `tools/release-windows.ps1` 顺序执行 `core/runner/ui/docs/match`。
- 门解析唯一工具链（`<channel>-x86_64-pc-windows-gnu`）并钉在门进程上，逐 scope 显式透传 `-Toolchain`（不依赖 verify.ps1 的删除分支）；每个 scope 结束后探测实际 rustc host 并断言为 GNU，漂移为 `VERIFICATION_TOOLCHAIN_MISMATCH`。
- GNU C 前置检查在首个长构建前运行：`gcc` 必须能编译 C、`dlltool` 必须能生成导入库；缺/坏为 `PREFLIGHT_GNU_C_MISSING` / `PREFLIGHT_GNU_C_BROKEN`，`-SkipQualityGates` 降级为警告（发布包不编译 C）。
- 冷启动前置：验证循环前构建 `runner/sico-runner` debug 二进制并导出 `SICO_RUNNER`，使 `crates/sico-cli` 集成测试在 fresh worktree 上通过。
- `release-manifest.json` 记录实际 rustc/cargo、逐 scope 退出码、日志路径与 SHA-256，以及 `toolchain.name` 和逐 scope `toolchainHost`。
- `tools/validate-release-manifest.ps1` 拒绝缺 scope、重复/未知 scope、非零退出、无效应答、非 GNU 工具链名和逐 scope 非 GNU host；`test-release-manifest.ps1` 含缺 runner、MSVC host、缺 host、非 GNU 工具链名四类反向测试与 `release-windows.ps1` 源码契约断言。
- 安装器编排覆盖 install → version/run → upgrade-over-existing → version/run → uninstall；dirty 调试候选已实际走完该链和两套 smoke，输出明确不可发布。

## 剩余出口

1. **已解除（2026-12-23）**：本机现已安装 MinGW-w64 `gcc.exe` 16.1.0 + `dlltool.exe` 2.46.0（WinLibs POSIX UCRT），GNU C 前置探针通过，`verify.ps1 -Scope core`（121/121）与 `-Scope runner -RunnerPartition fast`（1/1 + 76/76）均在 `1.100.0-x86_64-pc-windows-gnu` 下全绿；`tools/release-windows.ps1` script smoke 已补空 stdin 管道。
2. 前置闭合后，在干净已提交 SHA 上无跳过运行 `tools/release-windows.ps1`。
3. **已闭合（2026-12-23，修复 `sico-init` 时间戳后复测）**：`tools/internal/package-windows-installer.ps1` 固定输入文件 DOS 时间戳至 `1980-01-01T00:00:00Z` 并归一化全部 52 个 `.rsrc` `IMAGE_RESOURCE_DIRECTORY.TimeDateStamp` 与 PE `OptionalHeader.CheckSum`；两次独立 clean GNU build 对比全部 **10/10 发行资产逐字节一致**（`MISMATCHES=0`，含 `sico-init*.exe`、`release-manifest.json`、`SHA256SUMS` 与全部 3 个 ZIP），并完整通过真实 install / upgrade / version / uninstall 验证，见 [`2026-12-23-gnu-two-clean-builds-reproducibility.md`](../evidence/m25/2026-12-23-gnu-two-clean-builds-reproducibility.md)（待提交后在干净 SHA 复验）。
4. Windows Sandbox 内以只读输入完成 install/run/upgrade/uninstall，输出单独写入证据目录。
5. 分别发布 v1.0 release 与项目 §13 completion 裁决；干净主机、签名和外部门未闭合时保持 NO-GO。

## 验证

```powershell
powershell -File tools/test-release-manifest.ps1
.\tools\verify.ps1 -Scope docs
.\tools\release-windows.ps1   # 仅干净候选 SHA
```

当前阻塞与接手路径见 `docs/handoff-current.md`。
