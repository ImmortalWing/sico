# WP1：M25 候选工程

> 状态：编排已实现；正式候选证据未完成。规范真源为 `strategy-review-replan-v1.md`、`M25-release-v1-completion.md` 和 `release-gate-contract-v1.json`。

## 目标与边界

生成一个候选 SHA 可追踪、五 scope 可复核、产物可复现的 unsigned v1.0 RC。dirty 调试产物保持 `publishable=false`；不隐式提交、打标签、发布或把延期项判成 GO。

## 已实现

- `tools/release-windows.ps1` 顺序执行 `core/runner/ui/docs/match`。
- `release-manifest.json` 记录实际 rustc/cargo、每个 scope 的退出码、日志路径和 SHA-256。
- `tools/validate-release-manifest.ps1` 拒绝缺 scope、重复/未知 scope、非零退出和无效应答；`test-release-manifest.ps1` 含缺 runner 反向测试。
- 安装器编排覆盖 install → version/run → upgrade-over-existing → version/run → uninstall；dirty 调试候选已实际走完该链和两套 smoke，输出明确不可发布。

## 剩余出口

1. 在干净已提交 SHA 上无跳过运行 `tools/release-windows.ps1`。
2. 两次独立 clean build 比较全部发布资产，而非只比较两个 EXE。
3. Windows Sandbox 内以只读输入完成 install/run/upgrade/uninstall，输出单独写入证据目录。
4. 分别发布 v1.0 release 与项目 §13 completion 裁决；干净主机、签名和外部门未闭合时保持 NO-GO。

## 验证

```powershell
powershell -File tools/test-release-manifest.ps1
.\tools\verify.ps1 -Scope docs
.\tools\release-windows.ps1   # 仅干净候选 SHA
```

当前阻塞与接手路径见 `docs/handoff-current.md`。
