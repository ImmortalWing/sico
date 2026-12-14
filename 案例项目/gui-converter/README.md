# 案例项目/gui-converter — 指针（应用已迁至 Sico Prism）

> 状态：**目录仅保留指针 README，不再持有应用副本**（STEP-0718）。

GUI 格式转换器参考应用（原 PRJ-0001，Sico 原生 UI 库 `sico:script/ui@1` 的
clean-room consumer）已迁出本仓库，现位于：

```
D:/SorftWare/Sico Prism/apps/converter/
```

其中包含 `converter.sico`、`pkgs/image_codec.sapp`、`sico-lock.json` 和本
README。本仓库不再保存任何副本；应用源码、包二进制与锁文件只在 Sico Prism
仓库中维护。

## 跨仓库路径契约

- 端到端证据测试 `runner/sico-runner/tests/g6_converter_pilot.rs` 通过
  `SICO_PRISM_APP_DIR` 解析应用目录（未设置时回退到仓库根旁的兄弟目录
  `../Sico Prism/apps/converter`）；目录缺失时**大声失败**并指名路径与
  所需的 Sico Prism 兄弟仓库，绝不静默跳过。
- 包再生成器 `crates/sico-cli/tests/generate_pilot_packages.rs`
  （`generate_image_codec_package`）使用同一解析规则。
- `tools/verify.ps1` 的 `ui` 与 `runner` 两个 scope 都导出 `SICO_PRISM_APP_DIR`；
  它经 `git rev-parse --git-common-dir` 定位**主检出**根（非当前 worktree 根）再拼
  `../Sico Prism/apps/converter`，因此在 git worktree 里也解析正确。

## 验证

```powershell
$env:SICO_PRISM_APP_DIR = 'D:/SorftWare/Sico Prism/apps/converter'
.\tools\verify.ps1 -Scope ui
```

历史与证据契约见
[`docs/steps/STEP-0718-move-gui-project-to-prism.md`](../../docs/steps/STEP-0718-move-gui-project-to-prism.md)。
