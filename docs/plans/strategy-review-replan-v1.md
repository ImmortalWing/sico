# 策略审查与执行重排 v1

> - status: planning baseline accepted by owner；implementation pending
> - registered: 2026-12-17
> - owner directive: 「我同意你的所有建议，先保留为计划然后再深入探讨一下，进一步优化计划」
> - scope: 当前主干全部 22 份 ADR、现行 owner 决策、M22/M24/M25/M27/M28 及相关发布与证据治理
> - step reservation: 不预留 STEP；只有入口条件和有界出口测试同时满足时才顺取
> - gate discipline: 本计划不翻门、不接受具体 ADR/RFC 修正案、不授权 commit/push；实际合同变更仍在对应实施步骤中逐项登记

## 1. 背景与实测基线

当前技术基线继续采用 Rust、Wasmtime、WebAssembly Component/WIT、默认拒绝能力、强类型 IR 和确定性离线渲染。需要优化的是交付顺序、投入止损、合同传播和证据治理。

2026-12-17 在 `dev` / `27e123a` 的只读审查确认：

- `tools/verify.ps1 -Scope docs` 通过。
- `tools/verify.ps1 -Scope match` 失败：`CENSUS_MISMATCH expected=546 actual=549`。
- `docs/STATUS.md` 仍把 546 站 / 136 组称为当前账本，必须先用真实扫描结果恢复一致性。
- M22 取消永久 stop-loss 后，M25 入口和双实现登记册仍保留“永久 NO-GO / stop-loss 形式满足”的旧口径。
- M25 的语言 freeze 文本写 batch 1–3，而现行依赖包含已接线的 batch 4；M24 overall 与 M25 所需的 G1–G6 机制子门也需要明确区分。
- M27 的 env/process/fs-dir 宿主能力已有不同程度实现，但除 env 时钟对外，主要源级面仍不可达；后续工作必须以 compiled-from-source 端到端切片为交付单位。

## 2. 总策略

采用“一条发布关键路径 + 三条受控后续轨”：

1. **关键路径 A：现行合同与证据恢复**。
2. **关键路径 B：M25 最小可信 v1.0 候选与正式发布裁决**。
3. **后续轨 C：M27 Harness 垂直切片与仓库狗粮**。
4. **后续轨 D：M28 基础交互优先，动效和扩展控件随后**。
5. **后续轨 E：M22 停止扩张 SOA，v1.0 后按 ADR-0017 Option A 做 records 重基线**。

外部应用继续独立于 M/STEP 和 v1.0 发布门。Android、生产身份、公网部署、无凭据 live-model 和硬件加速继续保持具名外部门。

## 3. 工作包

### WP0-A：阻塞性证据恢复（最高优先级）

- 查明 match 账本从 546 到 549 的三个新增站点，按既有 census 流程恢复新鲜度；不得只改期望数字掩盖差异。新站点先进入 `pending`，只有真实固件测量后才能取得 verdict。
- 将 M25 入口改为“M22 当前 NO-GO 且已明确解耦发布门”，取消对已撤销永久止损状态的形式依赖。
- 同步双实现登记册、现行 handoff、M22/M25 计划和 ADR 索引；历史报告原文保留，以增补说明代替改写历史。

退出条件：现行权威文档不再依赖已撤销裁决，`docs` 与 `match` 均绿，新增站点具有如实证据状态。

### WP0-B：最小发布合同

- 新建 `release-gate-contract-v1.json`，逐项冻结接受的 RFC、语义规则快照、UI 子门、签名状态、验证 scope、平台与证据等级。它描述“发布要求”，不替代 `tools/release-windows.ps1` 生成的产物级 `release-manifest.json`。
- 候选 SHA、实际工具链、命令结果和产物摘要写入每次发布的证据记录及现有 `release-manifest.json`，不写回发布要求本身，避免自引用。
- 当前有效决策登记只覆盖 M22/M24/M25/M27/M28、ADR-0020 和发布相关裁决，至少记录 `id`、`status`、`superseded_by`、`release_gate`、`evidence` 和 `revisit_when`。不全量回填历史，不生成重复散文。
- 校验器只检查可机械证明的性质：ID 唯一、引用存在、supersession 闭合、发布门引用有效、状态词汇合法。语义正确性仍由运行证据决定。

退出条件：release-gate contract 能机械列出每项发布要求及其证据入口，现有产物 manifest 继续承载精确候选身份。
**状态（M79 更新，2026-12-18）**：契约（38 要求 / 11 门）与登记（10 裁决）已冻结（M78）；校验器 `tools/validate-release-gate-contract.ps1` 已接线为 `.\tools\verify.ps1 -Scope docs` 的**最后一个显式步骤**（M79），汇总行 `VALIDATE_RELEASE_GATE_CONTRACT_OK requirements=38 gates=11 decisions=10` 打印于 PASS 行。scope 级 revert-red 已证明：腐蚀契约（`"path": "SEMANTICS.md"` → `"path": "SEMANTICS-MISSING.md"`）→ `-Scope docs` exit 1 命名校验器（`PATH_MISSING …` / `VALIDATE_RELEASE_GATE_CONTRACT_FAIL failures=2`）；从 `%TEMP%` 逐字节恢复（sha256 `6e72a5cc…`）→ exit 0。退出条件满足，本工作包完成；契约/登记内容未再改动（sha256 `6e72a5cc…` / `d96eb8ab…` 与 M78 冻结一致），证据与命令见 `docs/evidence/m25/2026-12-18-release-gate-contract-verify-wiring.md`。
### WP0-C：非阻塞治理清理

同步 ADR-0009/0010/0011 状态、ADR-0021 的 proposed 残留文字、M27/M28 已接受入口门和 `check-status-truth.ps1` 的过时注释。该项不得拖延 WP1；只有影响现行合同理解的部分才提升到 WP0-A/B。

### WP1：M25 候选工程与正式发布裁决

- 发布范围只含 release-gate contract 中的语言/Runtime/Host 核心、M23、已接线 batch 4、M24 G1–G6 机制子门、WP2 最小 UI 和 M19 发布工程。
- 复用并必要时扩展现有 `tools/release-windows.ps1` 门禁，完成干净 Windows 主机 install/run/upgrade/uninstall、双次 clean build，以及 `core`/`runner`/`ui`/`docs`/`match` 全量证据。独立 runner、UI 和 match 结果必须进入发布证据，不能由根 workspace 绿灯代替。
- Authenticode 仍为正式签名发布条件时，先生成明确未签名的 release-candidate 证据包；正式 v1.0 GO 等签名演练完成。RC 只是证据通道/候选标签，产物版本仍等于 workspace 版本，不提前创建 `v1.0` 标签或 bump `1.0.0`；现有 unsigned development release 通道可复用其打包能力。
- M22、自举完成、外部 GUI/PDF、M27 和 M28 的 `ui@2`/动效扩展均不成为新增发布门。

退出条件：分别发布 v1.0 release 与项目 §13 completion 裁决；任何 deferred 不转成 complete。

### WP2：UI 最小可用能力（正式 v1.0 GO 前）

复用已接受的 RFC-0064/0065 版本边界，不创造第三套“最小 UI”合同：

- 保持 `ui@1.0.0` 不变，保留 M24 G1–G6 机制证据。
- 以 `ui@1.1.0` 承载 `wait-event`、下拉弹层与 `select`、显式主/次按钮角色、禁用态和键盘焦点；这些属于已接受合同的 U1/U2 子集。
- 真双击可见窗口走 ADR-0022 的 host-side `PresentationMode`，不增加 guest 状态。
- 该工作可登记为 M28 U1/U2 的发布切片，但 M28 overall 与 `ui@2` 不因此成为 M25 门，也不因部分交付而翻 GO。

动效和 `text_input`/checkbox/toggle/slider/card/divider/scroll/tabs 等 `ui@2` 扩展控件留在后续阶段。若 owner 后来选择不做 WP2 就发布，则必须修订 M25 合同并把 UI 标为 experimental；默认计划是完成 WP2 后再给正式桌面 UI v1 GO。

退出条件：真实 Windows 窗口证据与离线确定性证据分别成立；离线帧不读时钟，`ui@1.0.0` 字节与语义保持兼容，`ui@1.1.0` 的每个公开函数都有源到真实 runner 的证据。

### WP3：M27 Harness 垂直切片

已合并的 provider、ABI 证明和 env 时钟对全部保留，不回撤；暂停继续增加不可从源触达的同族表面。按以下顺序交付：

1. **env 小切片**：先用 `env.list_keys` 复测既有 import/lowering 样板，再完成 `env.get` 的 `Result[Option[Text], EnvError]` 源绑定和 compiled-from-source e2e；`env.platform` 最后。已完成的时钟对继续作为回归。
2. **fs-dir 最小切片**：先接 `list-entries` 或有界 `walk`，文件内容暂用已可达的 `fs.read`；不把 stream resource 源绑定作为首个消费者的前置。
3. **首个狗粮**：用上述能力替换 `validate-selfhost-comment-discipline.py` 或同等静态扫描脚本，与既有实现做正反例对拍。首个可用消费者落地后再补大文件流式读写。
4. **process 最小切片**：完成 ADR-0021 安全修订后，只开放一个有界捕获式子进程调用，验证 alias、argv、env、cwd、timeout/cancel 和进程树清理，再考虑多步验证编排。
5. 再扩 Harness stdlib、MCP、更多脚本替换和 AI 对比评测。

每个公开 host 能力必须同时交付：源级类型检查、Component import、capability closure、真实 runner 和至少一个负向/limit+1 案例。没有 compiled-from-source 证据的能力只能登记为 provider-level，不得计入 guest-visible 完成度。

退出条件：首个真实狗粮脚本 100% verdict parity，且全部门禁通过；process 的开放不反向拖延此前已完成的 fs-dir 消费者。

### WP4：M22 records 重基线与自举闭环

- 立即冻结新的 SOA 功能扩张；允许修复影响 Rust oracle 的正确性缺陷和维护当前证据。
- v1.0 后执行 ADR-0017 Option A records 重基线，不重写历史账本，新表面建立新基线。若 records 可执行面不在 v1.0 freeze 内，其实现和新 surface 明确归入 v1.1，不回写 v1.0 快照。
- 自举出口采用 ADR-0015 修正案：跨实现语义等价、validator、E2E、自身 `B == C` 字节不动点、`.sapp` 信任链与真实预算。
- 进度只认整文件通过、真实自编译、`B == C` 和预算，不把首个拒绝位置或站点数量当完成度。
- 每次 R-review 作出 continue/pivot/pause 决定；暂停不等于永久 NO-GO。

退出条件：M22 七门和 R6 出口审计逐项有真实证据，Rust oracle 永久保留。

### WP5：M28 后续交互与控件

顺序固定为：WP2 基础可用性 → 高频控件 → 120–180ms 可开关动效 → U4 预算与出口审计。主/次角色与无障碍已随 WP2 的 `ui@1.1` 交付，后续只做回归，不重复建设。ADR-0022 的 presentation overlay、独立动画时钟、reduced-motion 和离线零时钟约束保持不变。

### WP6：生产身份与后续生态

在生产实现前修订 ADR-0003/0004/0006 的身份衔接：稳定的 `PublisherId` 决定应用与存储身份，`SigningKeyId` 可以轮换；开发密钥迁移和生产恢复必须显式验证。现有 development-only 的 `SICO-STORAGE-ID-V0` 和 Desktop v0 字节保持不变；生产身份采用新版本和显式迁移。该项不进入 v1.0 内部关键路径。

## 4. ADR 处置清单

| ADR | 计划处置 |
|---|---|
| 0001 | 保持 Host 命名 |
| 0002 | 保持 Wasmtime/Cranelift；Android/Pulley 等设备证据 |
| 0003 | v0 保持；生产身份分离经修正案处理 |
| 0004 | 保持开发生命周期；生产轮换前修订身份规则 |
| 0005 | 保持 deferred |
| 0006 | 保持 role-separated production trust |
| 0007 | 保持模块化单仓与机器边界 |
| 0008 | 保持只读 registry origin |
| 0009 | 保持架构；按实际证据同步 accepted/implemented 状态 |
| 0010 | 保持单 Store；同步 M11 GO 后的状态 |
| 0011 | 标为预算已由 0012 取代，协议与评分纪律继续有效 |
| 0012 | 分离阶段门与长期目标；增加语义正确和 canonical byte-exact 双轴 |
| 0013 | 保持 GDI v0；真实消费者需要时再评 WGC |
| 0014 | 保持 JS canonical-ABI shim；同步 DIRECTION 的传输层措辞 |
| 0015 | 保持 2026-11-28 修正案 |
| 0016 | 保持编译单元边界；现行引用对齐 ADR-0015 修正案 |
| 0017 | 保留 Option A；停止继续扩大待重写的 SOA |
| 0018 | 保持 Direct2D/DirectWrite 自绘与 unsafe 隔离 |
| 0019 | 保持 digest-pinned Rust package core 与可复现验证 |
| 0020 | 正式追认或拒绝；核心持有规范真源，证据主机规则另行修订 |
| 0021 | process 源开放前补强权限表述、pin 策略和 Unix 零孤儿口径 |
| 0022 | 保持呈现层架构；实施顺序按基础可用性优先 |

## 5. 专项决策规则

### AI 质量

ADR-0012 的“所有 target 达成”与 B-repair 0.833 < 0.850 必须在下一次合同同步时拆开：强制 release floor、owner 接受的阶段例外、长期 §13 target 分别命名。保留 byte-exact 指标，同时以新协议版本增加 compile/build/run 语义正确率，历史 v1 分数不回算。新语义指标先 report-only，取得真实基线后再通过 ADR 设数值门。历史 DeepSeek 0.9095 只绑定原模型别名、日期、提示词和语料。新 live-model 运行继续受 owner 凭据与成本门控。

M23 item 3 的 A0 语料保留为历史证据，不用于证明或否证当前语法的 typed-literal 设计；未来复测必须使用当前可编译 profile 和真实消费者。

### Harness 进程安全

ADR-0021 的 Job Object/进程组只证明生命周期包含，不等于原生子进程文件/网络/权限沙箱。开放 process 源绑定前：

- 将能力明确命名为 supervised process execution，并在用户文档中原样呈现子进程权限边界。
- 高完整度模式强制 digest pin；非 pin 路径必须显式选择 trusted-host-tool 语义。
- Unix daemonization 逃逸从“零孤儿”保证中排除；若需要强保证，使用可验证的 cgroup/namespace 路径或 fail closed。
- 默认不跟随 symlink；确有消费者时再开放 follow-symlinks。

### RFC-0057 与语言演进

RFC-0057 在 v1.1 可重新评估，但必须有至少两个当前 profile 的真实消费者和完整 RFC-0033 证据。应用属于核心仓库还是外部仓库，不得作为语言通用能力的取舍依据。

## 6. 治理优化

目标授权、技术合同接受、完成裁决分开：

1. owner 决定产品目标、风险接受和外部资源。
2. ADR/RFC 可在书面委托范围内由技术维护者审查，委托必须记录范围与有效期限。
3. GO 只由可执行证据产生，目标指令不批量隐含接受合同或门。

历史 STEP 不重编号、不回收；新步骤由工具检查唯一性。现行文档只引用有效决策，历史报告保持原文并链接替代者。

## 7. 全局止损与反扩张规则

- 任一工作包发现自身或其依赖证据为红，先恢复该证据，再开同族新能力；无关轨道的已知红项只登记，不扩大本工作包范围。
- 任一新增 host provider 没有源级消费者，不继续扩同族 provider。
- 任一 UI 片破坏离线确定性、兼容性或真实窗口证据，停止后续 UI 扩展。
- M22 连续复审没有整文件、真实自编译或不动点进展时暂停扩张，转入路线复审。
- 新 live-model、生产签名、公网、移动和硬件工作没有 owner 输入时不启动。

## 8. 优化后的依赖、并行度与取舍

### 8.1 依赖图

```text
WP0-A 证据恢复
  → WP0-B 最小发布合同
      → WP1 RC 工程 ───────────────┐
      → WP2 ui@1.1 最小可用 UI ────┤
                                   ├→ M25 正式 GO / NO-GO
干净主机 + 签名通道 + 全量证据 ────┘

M25 后按价值串行开启：
WP3 env → fs-dir → 首个静态扫描狗粮 → process → 更多 Harness
WP4 records/v1.1 → 自编译 → B == C
WP5 ui@2 → 动效 → M28 出口审计
```

WP0-C、生产身份研究和历史文档归档不占关键路径。RC 可以提前暴露集成问题，但 RC 的生成不等于 M25 GO。

### 8.2 在制品上限

同时最多保留“一个发布/维护轨 + 一个新能力轨”。`selfhost/parser.sico`、`selfhost/codegen.sico`、runner 热点文件继续遵守单写入方；新轨道只有在当前能力片取得有界出口证据或明确暂停后才能开启。已合并工作保留，已暂停轨道只维护证据和正确性，不继续铺新表面。

### 8.3 明确取舍

- WP2 会增加 v1.0 前的 UI 工作，但交付的是可操作的桌面 UI；选择跳过 WP2 时必须接受 experimental 标签。
- 暂停 SOA 会推迟短期自举前沿，换取 records 重基线后更低的长期维护成本。
- fs-dir 先于 process 让 M27 更早获得低风险真实消费者，同时把高权限子进程留在安全修订之后。
- 决策登记只覆盖现行关键裁决，牺牲一次性“整理所有历史”的整齐度，换取最小治理成本。
- 新 AI 指标在取得基线前不设硬门；现有数值预算不因新协议而静默重算。

## 9. 验证与报告

每个实施步骤按风险运行相应 scope；发布候选至少运行：

```powershell
.\tools\verify.ps1 -Scope docs
.\tools\verify.ps1 -Scope match
.\tools\verify.ps1 -Scope ui
.\tools\verify.ps1 -Scope runner
.\tools\verify.ps1 -Scope core
.\tools\release-windows.ps1
```

`release-windows.ps1` 的现有质量门继续保留，不能用上述分散命令替代其统一产物编排。发布证据聚合器可以后续增加，但不得隐藏下载、跳过质量门或把不同 SHA 的结果拼成一次候选证据。

所有结果绑定精确候选 SHA、平台和工具链。根 workspace 的 GNU 权威工具链和当前 release 脚本目标不在本次重排中更换；替代 MSVC 证据单独命名。证据标签继续使用 `internal-fixture`、`clean-room-consumer`、`external-pilot`、`production`，不得互换。

## 10. 当前下一项（2026-12-18 实施刷新）

WP0-A（STEP-0743/0745）与 WP0-B（M78/M79）已完成：match 账本为 549 站 / 136 组、0 pending / 0 陈旧，发布契约与校验器已接线。当前双线为：

1. **WP1**：在干净已提交 SHA 上运行完整候选编排，补齐双次 clean build、Windows Sandbox D1–D3 与签名/发布裁决；dirty 调试产物不得冒充正式候选。
2. **WP2**：核心 `ui@1.1` 与 Prism 转换器迁移已实现并通过 UI/九用例回归；八张真实窗口帧已目视审核，剩余前六张的纯离线确定性导出。

当前接手细节见 `docs/handoff-current.md`；M22 WP4 维持冻结新 SOA 扩张。
