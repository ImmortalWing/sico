# WP2：Sico Prism 真实消费者

> 状态：2a、ui@1.1 迁移、九用例、六张纯离线双进程一致帧与两张交互真实窗口帧全部完成并目视审核。Prism 不新增核心发布门；gallery 迁移归后续 U4。

## 已交付

- `run-app.ps1` 保留子进程退出码，补齐 picker/package/fs 参数，拒绝陈旧二进制并记录 SHA-256/HEAD；交互启动显式传入 `--show-window`。
- `show-capture.ps1` 校验尺寸、记录 DPI、连续抓两次比对哈希，不残留 TOPMOST；`export-baseline.ps1` 清理陈旧 BGRA 并核对逐文件摘要。
- 转换器用现有 `bytes.at`、位运算、`u64.from_i64`、`bytes.slice` 完成 PNG→PNG 重编码；RFC-0057 保持 withdrawn。
- 880×560 中文布局、`ui-smoke` 有界自动化、默认 run-until-closed；已迁移 primary `button_role`、四事件和 `wait_event`。
- `verify-converter.ps1` 九用例全绿：坏签名、截断、尾随、超尺寸、非法颜色、取消、保存失败、重复字节稳定、批量采样。
- DESIGN/ADR/token parity 已登记 `prism-v1.1`、16 色和 16 组对比度；强边界对 background/surface ≥3:1。

## 合同边界

- 主仓库 `-Scope ui` 仍是五套基础测试；Prism 九用例单列为 `clean-room-consumer`。
- `fs.write` 非原子；写前失败无输出，宿主写中途原子性留后续 RFC。取消允许无输出或完整合法 PNG，禁止损坏部分文件。
- Prism v1 排除 U3/动效；文本角色/语义色延后续 RFC，首版使用单字阶、明确文字状态和 guest 路径省略。
- `focus.png`/`dropdown.png` 是交互抓帧；其余六帧是离线确定性证据。

## 剩余出口

1. [后续] `gallery` 全量迁移至 `ui@1.1` 并重冻结受影响 baseline/gallery 帧（归 M28 U4）。
2. [已完成] 生成 `empty/ready/progress/success/error/narrow-long-path` 六张纯离线帧，验证双独立无头进程摘要一致并逐张目视审核（`tools/export-converter-offline.ps1` + `sico-runner --dump-frame`）。
3. [进行中] 两仓库规定验证复验中；外部发布门（干净 SHA、Sandbox、签名）独立追踪。

## 验证

```powershell
powershell -File tools/test-run-app.ps1
powershell -File tools/test-capture-tools.ps1
powershell -File tools/test-converter.ps1
powershell -File tools/verify-converter.ps1
powershell -File tools/check-token-parity.ps1
powershell -File tools/check-contrast.ps1
```
