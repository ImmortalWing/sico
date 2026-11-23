# M22 重启评估——按层「保留 / 重构 / 重写」

> 状态：2026-09-24 起草，作为 R0 决策输入（M22–M26 路线重规划 v1
> §3、STEP-0264）；仅用于规划——它盘点现状、判断重启会丢弃什么，
> 并定义在每种 R0 选项下「重新实现 M22」的含义；不冻结任何契约，
> 不预留任何 STEP 编号。

## 1. 问题与方法

Owner 提问（2026-09-24）：「查看M22已有步骤，是不是需要回退重新开始。
规划好之后重新实现M22。」方法：对每个 selfhost 层做实测盘点
（行数取自 `wc -l selfhost/*.sico`，2026-09-24 工作树），
评审的结构性发现（`docs/reports/m22-quality-review-2026-09-20.md`），
评审后的 STEP 轨迹（0260–0262 + 未提交 WIP），
以及逐层的「保留/重构/重写」判定。本次评估未修改任何代码。

## 2. 资产盘点（实测）

| 层 | 文件（行数） | 是什么 | 判定 |
|---|---|---|---|
| L1 formatter | `formatter.sico` (827) | S1：在冻结的 215 源语料上逐字节等同且幂等；经真实 runner 运行于自身源文件之上 | **保留。** 已闭合切片，真实差分证据 |
| L1 checker 子集 | `compiler_lexer.sico` (462), `compiler_parser.sico` (686), `compiler_semantics.sico` (749), `checker.sico` (42) | S2：215/215 冻结结果（116 词法 / 34 恒等 / 65 接受 / 0 不支持） | **保留 + 加固**（指纹规则 P2、sha 门禁） |
| 语料 + 测试台架 | `corpus-v0.json`, `script-build-corpus-v0.json`, `tools/validate-step-0245/0261.ps1`, `tools/fixtures/step-0NNN/`, STEP-0254 预备编译器测试台架（66.99 s 串行套件） | oracle、证据链与迭代回路 | **无条件保留。** 重启会重新买下最昂贵的基础设施 |
| S3/S4 lowering 机器 | `parser.sico` (12,739 — 占 selfhost 的 75%) | 无损 token 遍历 + 声明解析 + 通用 lowering 机器（直线环境、守卫链、带打包帧栈的 general-while、gw 最后手段路由） | **保留机器；重写决策待 R0**（§4） |
| 集成编译器 | `compiler.sico` (430) + `parser_driver.sico` (49) | 连接模块化链路的 Component；S5 codegen 接缝 | **保留 + 扩宽**（S5 是已声明的队列项，而非缺陷） |
| 旧版 S3 lexer/parser | `lexer.sico` (117), `tokens.sico` (459), `declaration_parser.sico` (371) | 集成前的单元；评审 P2 指出与 `compiler_lexer`/`compiler_parser` 近乎重复 | **整合**进模块化链路；不维护两个 lexer |
| Rust oracle + 差分测试 | `runner/sico-runner/tests/selfhost_*.rs` | 每次差分测试的另一半 | **保留**——Rust oracle 永不退役（M22 非目标） |

工作树状态（按 AGENTS.md §1 保留，本次评估未提交）：
`parser.sico` +228/−34 将 `parameters_ir` 朝 `Map[Text,U64]` 参数面扩展
（`nearest_match` 前沿、`E-SH-IR-UNRESOLVED`），带括号深度感知的逗号计数，
另有 `selfhost_compiler.rs` 中的 `dump_nm_region_ir` oracle 探针。
这是 STEP-0262 线路上连贯的下一前沿工作，不是临时草稿；在任何重启波次
落地前，它要么作为独立 STEP 落地，要么其价值被吸收进重写后的源码。
此处保持原样。

## 3. 判定：不做 git 级回滚；三层重启

**整体回滚（放弃 STEP-0178→0262，从干净树重启 M22）基于证据被否决：**

1. 已闭合切片是真实的。S1 逐字节等同 + 幂等与 S2 的 215/215 闭合，
   是关于 *corpus* 的差分事实，与 S3/S4 源层的组织方式无关。
   重新推导它们会重复已付出的工作并增加重冻结风险。
2. 基础设施是昂贵的那一半。冻结语料、验证器、fixtures、
   快 12× 的预备编译器测试台架，以及 Rust oracle 套件，
   正是任何重启——无论是保守还是激进——第一天就需要的东西。
3. 轨迹已经转向。评审的「形状枚举机器」判定是在 `acb5113`
   （2026-09-20）实测的。此后 STEP-0260（general-while 收敛）、
   0261（打包 while 帧栈）与 0262（gw 最后手段路由）都是 *通用机器*，
   而非逐形状模板——formatter 覆盖率在三个 STEP 中从 30 个函数中的
   16 → 17 → 22。现在重启恰恰会丢弃评审所要求的泛化。

**因此「重新实现 M22」的含义是：在 R0 架构决策下重写 S3/S4 源层，
保留其余一切，并偿付整合欠账。** 两层确实值得重写，且两者都由
R0 而非品味决定：

- lowering 管线的 *数据模型*（`parser.sico` 内部的 SOA 并行数组 + JSON
  字符串载荷），以及
- selfhost 源码本身的 *作者形状*（M22 计划 §8 记录的仪式税，
  该 12.7k 行文件每行都在支付）。

## 4. 每种 R0 选项下「重新实现」的含义

### Option A——records RFC（`List[record]` 变得可执行）

在完整 RFC-0033 门控下向语言加入带版本的 record/struct 类型（字段访问、
record 字面量、类型化 record 列表）：显式 desugar、源码映射恒等、
formatter 幂等、类型化诊断、已测消费者。随后 selfhost 源码基于 records
**重写**——`parser.sico` 中的并行数组模拟与 `compiler_semantics.sico`
中的 18 个并行 `List[Text]` 列收缩为类型化形状。STEP-0270 后续的 EC-4
普查测得 16,931 行 selfhost 中有 360 行直接 list 仪式代码（2.13% 上限代理），
因此大的行数减少并未被证据支持。*lowering 机器的逻辑*与语言形状无关：
它们被重新挂载到基于 record 的 AST 上、对照 Rust oracle 重新逐字节验证，
而非重新发现。

- 成本：RFC 本身是一次重大语言面变更（parser、semantics、IR、verifier、
  codegen、formatter、diagnostics——整个 M3/M14 机制）。这是月级规模，
  且正是应用 profile 与 AI 生成代码想要的功能（M14/M23 人体工学）。
- 复用：corpus、测试台架、验证器、Rust oracle、S1/S2 切片、机器逻辑、
  S5 接缝。再收敛顺序：重写后的源码 → canary（formatter 再次逐字节等同）
  → selfhost 源码集 → S5 → S6。
- 触发条件：records 被判定为 *现在* 更好的投资（见 §6）。

### Option B——SOA 冻结 ADR

Struct-of-arrays 保留；一份 ADR 将其冻结为永久 self-host 架构，附书面规范
（列不变量、append-only 纪律、§5 的整合欠账作为强制后续项）。随后 S3/S4
源层**就地重构**，而非重写：从 `parser.sico` 中抽出通用机器进入带命名列契约
的模块，整合旧版 lexer/parser 单元，并让 lowering 保持在 canary 门控下
（重规划 §3 R2/R3）。

- 成本：数天到数周规模；无语言变更；corpus 内容的重冻结极小
  （逐字节等同是针对 Rust oracle 的，而 Sico 源是 *输入*，不是冻结字节
  ——只有重新基线化的 canary fixtures 会变动）。
- 上限：仪式税在 batch 3 落地（M23）前一直存在，因此 selfhost 源码
  每行持续支付冗长成本；每函数的收敛速度慢于 Option A 重写源之下
  可能达到的速度。

**评估建议：** Option B 是不确定下的默认；Option A 变得优先，若满足以下
任一：(a) R1 预算曲线显示 SOA 代码库的 fuel/行成本超线性到足以威胁 S6
闭合预算，或 (b) owner 判定 records 对 M14/M23 有价值且独立于 M22
（确实如此——同一份 §8 摩擦清单如此说明）。决策属于 R0 文档；本评估
提供上文的成本表。

## 5. 两种选项下都要偿付的整合欠账

1. **一个 lexer、一个声明 parser。** 退役 `lexer.sico` /
   `tokens.sico` / `declaration_parser.sico`，改用集成的
   `compiler_lexer` / `compiler_parser` 链路（评审 P2 重复；
   `tokens.sico:431-435` 中的 `<`-token 缺陷分支随之消亡）。
2. **指纹规则。** 用结构检查替换 `compiler_semantics.sico` 中的
   关键字指纹语义检查（E7001/E7002、`Stream` 字面量），或将其登记为
   带重命名安全语料的已声明子集限制（评审 P2）。
3. **`selfhost_checker.rs` sha 门禁。** 像 `bootstrap_bundle.rs` 那样
   校验 `source_sha256`（评审 P0-5 后续）。
4. **缩进即语义代理。** `same(raw, line)` 的声明/语句判别必须增加一个
   0 缩进 corpus 用例，或一项已声明拒绝（评审 P2）。
5. **工作树 WIP。** 在首个重启波次触及 `parser.sico` 之前，落地或吸收
   Map 参数 WIP（§2）。

## 6. 排序后的重启计划（「重新实现」顺序）

1. **先做 R1 插桩**（重规划 §3）：STEP-0261 风格验证器中的 canary 覆盖率报告；
   1k/4k/8k 行的预算探针，测量 *已消耗* fuel、栈高水位、墙钟时间；
   编译单元上下文草稿。这些数字是 Option A 对 Option B 的证据，
   且与决策无关。
2. **R0 决策**（owner，依据 §4 成本表 + R1 数字）：records RFC 或
   SOA 冻结 ADR。单一文档，有界。
3. **W1——整合**（§5 项 1–4）：机械式、corpus 守护、无 lowering 语义变更；
   套件 + canary 必须保持绿色。
4. **W2——按 R0 重写源层**：Option A → 基于 records 重写、重新挂载机器、
   再收敛 canary；Option B → 在 canary 门控下做机器抽取 + 模块拆分。
   无论哪种方式：S1/S2 切片与 Rust oracle 不动；每波都重新钉定 canary。
5. **W3——S5 扩宽 → S6 闭合 → S7 审计**，按 ADR-0015 与 M22
   计划的出口门，不变。

止损（重规划 R3）从 W2 S3/S4 起启用：连续 4 个实现 STEP，若当前阶段的
canary 增长为零且拒绝前沿未移动，则宣告 S6 在当前面上未获证明。停滞的
实现 STEP 计数；仅文档/测量的 STEP 不计数。当 formatter 达到 30/30 后，
剩余冻结的 selfhost 源码集差分即 canary。已接受的 Option A 决策保持登记；
止损触发 M23 Route B，而非未经评审的架构切换。

## 7. 入口门 / 出口门 / 非目标

**入口门：** STEP-0264 重规划已接受；本评估已登记（STEP-0265）；
工作树 WIP 已保留并处置（§2）。

**出口门：** §2 中每一层都带明确判定；任何 W2 源变更前 R0 决策文档已存在；
W1 整合落地时套件 + canary 为绿色；§6 的重启计划是约束性的执行顺序。

**非目标：** 不重写 git 历史或回退提交；不退役 Rust oracle；本文档不做
语言面变更（Option A 的 RFC 是独立契约）；不预留 STEP 编号；不做性能
声称；S6 的 A=B=C 契约不变。

## 8. 风险

- **沉没成本辩护。** 「保留一切」本身可能就是偏误。缓解手段是止损：
  四个停滞的 W2 S3/S4 实现 STEP 宣告 Route B，而已接受的 Option A 决策
  仍留在登记册中——本评估捍卫的是 *资产*，而非 *轨迹*。
- **R1 测量博弈。** Fuel 数字取决于输入选择；探针钉定 corpus 输入
  （来自冻结集合的 1k/4k/8k 行），而非临时程序。
- **Option A 范围蔓延。** Records 是应用 profile 特性；RFC 必须保持最小
  （仅 records + 类型化 record 列表），否则它会变成披着 M22 标签的
  M14 重写。
