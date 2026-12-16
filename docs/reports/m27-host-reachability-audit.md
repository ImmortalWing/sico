# M27 host-reachability 审计：一个编译产物能否调用 M27 host providers

- 报告：`docs/reports/m27-host-reachability-audit.md`
- 里程碑：M27（RFC-0060 fs-dir / RFC-0061 process / RFC-0062 env）与 M28（process 子进程）
- 分支：`feat/host-reachability-audit-can-a-compiled-s`（base: dev，worktree wt-35）
- 日期：2026-12-16
- 性质：**审计，不实现**。所有论断 pin 到 `file:line`，证据分三级（见 §1）。本报告只写 `docs/reports/**`，不含产品代码。

---

## 0. 结论速览（TL;DR）

- **env@1.2.0 / process@1.2.0 / fs-dir@1.2.0 三个接口，编译自 `.sico` 源均不可达。** 缺口不在 host 侧（runner 已常驻链接三个 provider 实例，CLI 标志齐全），而在**前端**：sico-ir / sico-semantics 的 intrinsic 表没有 `sico.env.*` / `sico.process.*` / `sico.fs.dir.*` 条目，sico-codegen-wasm 没有对应的 instance type 常量、扫描臂、import 分支与 lowering。
- **fs-read@0.1.0 / fs-write@0.1.0 / http@0.1.0 / http@0.2.0 / ui@1.0.0 五个接口，编译自源可达**，且有 `compiled-from-source` 证据（§4）。
- **sico-package 的能力臂（STEP-0731）与 runner 的链接对 env/process/fs-dir 目前是"死面"**：它们只对"已存在的 Component import 名"生效，而没有任何 `.sico` 源能产出这类 import（`sico:user/` 前缀在 lower.rs / packages.rs / package_builder.rs 三处硬编码，host provider 属于 `sico:script/*`，走不进去）。
- **M10 process-* 可观测性建议：DEFER（推迟）。** 添加 `process-invoked` / `process-completed` / `process-refused` 三类 event kind 不是自由 add 操作——`ExecutionEvent.kind` 是封闭白名单（sico-observability `lib.rs:379-395`），按仓库自身的 owner-gate 先例（RFC-0052 A2）属于**合同变更，需 owner 门**；且今日没有任何编译自源的 producer 能触达 process provider，事件只能靠 hand-encoded 夹具验证，端到端不可证。推迟到源可达切片落地后、与源绑定 RFC 同批处理最省。

---

## 1. 证据分级定义

审计把证据分为三级，逐接口标注属于哪一级：

| 级别 | 定义 | 判定方法 |
| --- | --- | --- |
| **compiled-from-source** | 纯 `.sico` 源经正常编译链（源 → parser → HIR → checker → sico-ir → sico-codegen-wasm → Component）产出 import 该接口的 Component，并经 runner 运行 | 测试用 `compile_source()` 编译 `tests/end-to-end/*.sico` 后跑真实 runner |
| **hand-encoded-component** | 测试用 `wasm_encoder` 直接手写 Component（`ComponentBuilder`），import 该接口，经 runner 运行 | 测试内部 `*_fixture_component()` / `*_instance_type()` 函数 |
| **direct-host-surface** | 测试直接调用 runner 的 typed provider 表面（`EnvHostProvider` / `FsDirProvider` / `run_captured_for_corpus`），不经 Component/Wasmtime 组件模型 | 测试 `const PROVIDER` / 直接构造 `link_env` 包装的 typed 函数 |

一个接口可同时有多级证据（例如 env 有 direct-host-surface + hand-encoded-component，但没有 compiled-from-source）。

---

## 2. 正常编译路径的层（reachable 接口的参照链）

为对照"缺什么"，先给出五个可达接口走通的完整链，作为"应有"的锚点：

```
.sico 源
  → lexer/parser（结构式，命名空间无关）            crates/sico-parser/src/lib.rs:271 parse()
  → sico-semantics checker 的 infer_stdlib_call      crates/sico-semantics/src/checker.rs:3292
        （封闭 intrinsic 表，例 fs.read @ checker.rs:3368-3376）
  → sico-ir intrinsic_signature                      crates/sico-ir/src/lib.rs:1480
        （fs.read @ lib.rs:1541-1547, http @ 1562-1568, http2 @ 1572-1578, ui @ 1652-1722）
  → sico-codegen-wasm script_emit 扫描臂              crates/sico-codegen-wasm/src/script_emit.rs:116-160
        （"sico.fs.read" => fs.read=true @ 121, "sico.http2.request" => http2=true @ 134, ui.* @ 136-148）
  → canonical.rs 常量 + instance type + import 接线   crates/sico-codegen-wasm/src/canonical.rs
        （FS_READ_INTERFACE @ 72, FS_WRITE @ 74, STREAMS @ 76, HTTP @ 92, HTTP2 @ 98, PICKER @ 121, UI @ 137；
          import 分支 @ 1836-1904；lower 接线 @ 1923-2085；import_count @ 292-299）
  → Component 携带 world.wit                          canonical.rs:746 push_str("world.wit", SCRIPT_WIT)
  → sico-package capabilities_for_imports             crates/sico-package/src/lib.rs:788-848
        （fs-read → storage.read @ 794-795, fs-write → storage.write @ 796-797,
          http@0.1.0 → network.connect @ 804-806, http@0.2.0 → network.connect @ 828-833,
          ui@1.0.0 → script.ui @ 840-841）
  → runner linker 常驻注册                            runner/sico-runner/src/lib.rs:1990-2030
        （link_fs @ 1991, link_fs_dir @ 2002, link_env @ 2008, link_process @ 2017, link_http @ 2024）
  → CLI 标志                                        runner/sico-runner/src/main.rs
```

关键机制事实（影响可达性判断）：

1. **`.sico` 源没有 `import` 语句。** host provider 通过**命名空间 intrinsic** `sico.<域>.<函数>(...)` 触达（`sico.fs.read`、`sico.http2.request`、`sico.ui.window`……）。lexer/parser 是结构式的、命名空间无关（`parse()` 只做定界符/声明结构校验），不白名单 `sico.*` 名字；因此 `sico.env.get(...)` **语法上可解析**，拒绝发生在语义/intrinsic 层。
2. **`sico:user/*` 包导入是唯一的"外部接口导入"通道，且前缀硬编码。** `module.import_signatures`（sico-ir `lib.rs:104-110`）只被 `sico:user/<interface>@<version>.<function>` 填充——前缀在 `crates/sico-ir/src/lower.rs:341` 与 `:351` 硬编码，在 `crates/sico-cli/src/packages.rs:347` 与 `crates/sico-codegen-wasm/src/package_builder.rs:272` 同样硬编码。host provider 的接口身份是 `sico:script/env@1.2.0` 等（属 `sico:script/*`），**永远走不进 `sico:user/*` 通道**。RFC-0039 §2.4 只覆盖 user-WIT 包，不含内置 host provider。
3. **codegen 只嵌入 `sico:script@0.1.0` profile，不嵌入 1.2.0。** `SCRIPT_WIT`（canonical.rs:17）= `wit/script-profile-v0/world.wit`（package `sico:script@0.1.0`，接口 `types`/`fs-read`/`fs-write`/`streams`/`http`，见 `wit/script-profile-v0/world.wit:2,30,38,45,84`）。env/process/fs-dir 定义在**独立文件** `wit/script-profile-v1/world.wit`（package `sico:script@1.2.0`，接口 `fs-dir @85`、`process @227`、`env @337`），codegen 不读它。**即便要支持，也必须像 http2/picker/ui 那样手写 instance type**（这些 instance type 在 canonical.rs 就是手写的：`fs_read_instance()` @1318 等；RFC-0052 A2 也明言"compiler hand-encodes the instance type"）。
4. **type-only 的 `sico:script/types` import 无需 host 注册**（Wasmtime 组件模型运行时擦除类型），而所有**承载函数的接口**（fs-read/fs-write/streams/http/http2/picker/ui/user/env/process/fs-dir）都必须在 linker 上显式 `linker.instance(...)` 注册（runner `src/lib.rs:1990-2030` 全量注册）。env/process/fs-dir 三个注册**都已存在且常驻**（见 §3），所以 host 侧不缺。

---

## 3. 逐接口裁决

### 3.1 汇总表

| 接口 | 源可达？ | 缺在哪一层 | 证据级别 |
| --- | --- | --- | --- |
| `sico:script/env@1.2.0` | **否** | 前端全套缺 intrinsic 名、instance type、import 接线、lowering；能力臂与 runner 链接**已有**（死面） | direct-host-surface + hand-encoded-component |
| `sico:script/process@1.2.0` | **否** | 同上 | direct-host-surface |
| `sico:script/fs-dir@1.2.0` | **否** | 同上 | direct-host-surface |
| `sico:script/fs-read@0.1.0` | **是** | 无（全链通） | compiled-from-source |
| `sico:script/fs-write@0.1.0` | **是** | 无（全链通） | compiled-from-source |
| `sico:script/http@0.1.0` | **是** | 无（全链通） | compiled-from-source |
| `sico:script/http@0.2.0` | **是** | 无（全链通） | compiled-from-source |
| `sico:script/ui@1.0.0` | **是** | 无（全链通） | compiled-from-source |

> 附带：`sico:script/streams@0.1.0` 与 `sico:script/path-picker@1.0.0` 同样源可达（streams 见 `tests/end-to-end/script-stream-*.sico`，picker 见 `picker_source.rs:1-24`），不在本审计清单内，仅作旁证。

### 3.2 `sico:script/env@1.2.0`（RFC-0062，STEP-0731 能力臂，M27 gate 3）

**裁决：不可达（前端缺）。** 分层证据：

- **lexer/parser/HIR：无缺口。** `sico.env.get("K")` 是普通三段点分调用路径，结构解析器接受（`parse()` @ sico-parser `lib.rs:271`）；名称解析在语义层。
- **sico-semantics checker：缺。** `infer_stdlib_call`（checker.rs:3292）的封闭表只有 `sico.fs.*`/`sico.http*`/`sico.stream.*`/`sico.picker.*`/`sico.ui.*` 等（例 @3312-3420），**无任何 `sico.env.*` 条目** → 落入 unknown-callee 类型化拒绝（checker.rs:2780 附近）。
- **sico-ir intrinsic 签名：缺。** `intrinsic_signature`（sico-ir `lib.rs:1480`）全表（至 `sico.ui.poll_event` @1715-1722，其后只有 collection/record_list 兜底 @1723-1735）**无 `sico.env.*`**。
- **sico-ir import_signatures：不适用。** 该表只承载 `sico:user/*`（lower.rs:318-358、前缀硬编码 @341/@351）；host provider 属 `sico:script/*`，永不进入。
- **sico-codegen-wasm canonical：缺。** 无 `ENV_INTERFACE` 常量（对比 `FS_READ_INTERFACE` @72、`UI_INTERFACE` @137）；无 `env_instance()`；import 接线 @1836-1904 无 env 分支；lowering 接线 @1923-2085 无 env；`import_count` @292-299 无 env 项。
- **sico-codegen-wasm script_emit：缺。** 扫描臂 @116-160 无 `sico.env.*` 匹配；lowering 分派 @4294-4330 无 env。
- **sico-package 能力臂：已有（死面）。** `capabilities_for_imports` @788-848：`import == "sico:script/env@1.2.0"` → `env.read`（`lib.rs:838-839`），常量 `SCRIPT_ENV_READ_CAPABILITY = "env.read"`（@101-103），`is_supported_capability` 含它（@850-867）。但此函数输入是**Component import 名列表**，须先有组件；无源能产出该 import → 该臂当前永不可触发（仅测试与 hand-encoded 组件会走到）。
- **runner 链接 + CLI：已有（死面）。** `link_env` 常驻注册 `linker.instance("sico:script/env@1.2.0")`（`env_host.rs:387`），wire `get`/`list-keys`/`platform`/`now-monotonic-ms`/`elapsed-ms`（`env_host.rs:377-417`）；prepare 链始终调用（runner `lib.rs:2008-2014`）；CLI `--allow-env KEY`（`main.rs:139-143`）与 `--secret-file` 注册（`main.rs:850` 附近，RFC-0037 登记）齐备。**host 侧无缺口，但无组件 import 它时是空转注册。**
- **测试证据：** `env_corpus.rs` —— direct-host-surface：`const PROVIDER: EnvHostProvider`（`env_corpus.rs:26`）+ 注入 `fixed_lookup`（@31-59），直接调 typed 表面；hand-encoded-component：`env_fixture_component()`（@862-954）用 `ComponentBuilder` 手写 import `sico:script/env@1.2.0`（`ENV_INTERFACE` @391，`env_instance_type()` @455），经真实 runner 运行。**无 compiled-from-source。**

### 3.3 `sico:script/process@1.2.0`（RFC-0061，STEP-0731 能力臂，M28）

**裁决：不可达（前端缺）。** 与 env 完全同构，唯差异点：

- **sico-ir / checker intrinsic 表：无 `sico.process.*`**（`intrinsic_signature` @1480 至 @1722、`infer_stdlib_call` @3292 起，均无）。
- **canonical / script_emit：无 `PROCESS_INTERFACE`、无 instance type、无扫描臂、无 import 分支、无 lowering**（对比 §3.2 同组锚点）。
- **sico-package 能力臂：已有（死面）。** `import == "sico:script/process@1.2.0"` → `process.spawn`（`lib.rs:836-837`），常量 `SCRIPT_PROCESS_SPAWN_CAPABILITY = "process.spawn"`（@98-100）。
- **runner 链接 + CLI：已有（死面）。** `link_process` 常驻注册 `linker.instance("sico:script/process@1.2.0")`（`process_host.rs:703`，函数 `validate → spawn → drain → wait` 路径在 `process_host.rs:688-703+`）；prepare 链始终调用（runner `lib.rs:2017-2022`）；CLI `--allow-exec ALIAS=PATH`（`main.rs:146-150`）、`--max-child-procs` / `--child-timeout-ms`（`main.rs:46`、`:4`）。**host 侧无缺口。**
- **测试证据：** `process_corpus.rs` —— **仅 direct-host-surface**：经 `run_captured_for_corpus`（`process_corpus.rs:25` 导入，`CorpusStatus`/`CorpusSpawnRequest`），驱动 `validate → spawn → drain → wait` 全路径，对真实宿主二进制（`ping.exe`，`process_corpus.rs:41-52`）。**无 hand-encoded-component、无 compiled-from-source。** 原生包含性证明（Windows Job Object / Unix process group）与字面 argv 字节精确证明在 `crates/sico-process-provider/tests/provider_corpus.rs`（`process_corpus.rs:15-18` 注明）。
- **注：** 子进程 argv/env 属敏感面，进程事件可观测性另见 §5（M10 推迟评估）。

### 3.4 `sico:script/fs-dir@1.2.0`（RFC-0060，STEP-0731 能力臂，M27 gate 2）

**裁决：不可达（前端缺）。** 与 env/process 同构：

- **intrinsic 表：无 `sico.fs.dir.*`**（`intrinsic_signature` @1480-1735、`infer_stdlib_call` @3292-3420 均无；`sico.fs.read/exists/write` 是 @0.1.0 的 `sico.fs` 域，不是 `fs-dir` 域）。
- **canonical / script_emit：无 `FS_DIR_INTERFACE`、无 instance type、无扫描臂、无 import 分支、无 lowering。** 注意 `FS_READ_INTERFACE`/`FS_WRITE_INTERFACE`（@72/@74）是 0.1.0 的 scoped file 通道，与 1.2.0 的 `fs-dir` 是不同的接口身份。
- **sico-package 能力臂：已有（死面）。** `import == "sico:script/fs-dir@1.2.0"` → `storage.dir`（`lib.rs:834-835`），常量 `SCRIPT_STORAGE_DIR_CAPABILITY = "storage.dir"`（@94-97）；`is_supported_capability` 含它（@850-867）。
- **runner 链接 + CLI：已有（死面）。** `link_fs_dir` 常驻注册 `linker.instance("sico:script/fs-dir@1.2.0")`（`fs_host.rs:605`，wire 入口见 @596-605+）；prepare 链始终调用（runner `lib.rs:2000-2006`）；CLI 复用 `--fs-read-root` / `--fs-write-root`（`main.rs:224-226`），**无独立 `--storage-dir` 标志**（fs-dir 的 grants 即 `FsGrants` 根集合，`link_fs_dir(&mut linker, fs)` @2002）。**host 侧无缺口。**
- **测试证据：** `fs_dir_corpus.rs` —— **仅 direct-host-surface**：`const PROVIDER: FsDirProvider`（`fs_dir_corpus.rs:28`），直接调 typed `FsDirProvider` 表面（`link_fs_dir` 包装的精确函数），对真实 fixture 树与真实 reparse point（@9-18）。**无 hand-encoded-component、无 compiled-from-source。**
- **WIT：** `fs-dir` 定义在 `wit/script-profile-v1/world.wit:85`（package 1.2.0 @62），codegen 不嵌入该文件（嵌入的只有 `SCRIPT_WIT` = profile-v0，canonical.rs:17）。

### 3.5 `sico:script/fs-read@0.1.0` 与 `sico:script/fs-write@0.1.0`

**裁决：可达，全链通。** 证据：

- intrinsic：`sico.fs.read`/`sico.fs.exists`（sico-ir `lib.rs:1541-1554`）、`sico.fs.write`（@1555-1561）；checker 同（`checker.rs:3368-3386`）。
- codegen：扫描臂 `"sico.fs.read" => fs.read=true` 等（`script_emit.rs:121-123`）；常量 `FS_READ_INTERFACE`（canonical.rs:72）、`FS_WRITE_INTERFACE`（@74）；import 分支 @1846-1854；lower 接线 @1925-1948。
- sico-package：`fs-read@` → `storage.read`（`lib.rs:794-795`）、`fs-write@` → `storage.write`（@796-797）。
- runner：`link_fs` 注册 `sico:script/fs-read@0.1.0`（`fs_host.rs:26`）与 `fs-write@0.1.0`（`fs_host.rs:45`）；CLI `--fs-read-root`/`--fs-write-root`（`main.rs:224-226`）。
- **compiled-from-source 证据：** `tests/end-to-end/script-file-transform.sico:56`（`sico.fs.read("input.txt")`）与 `script-fs-escape.sico:56`（`sico.fs.read("../secret.txt")`）为纯源夹具；runner 测试 `capability_state_machine.rs:15`（`include_str!("../../../tests/end-to-end/capability-state-machine.sico")`）与 `:30-43` 走 `compile_source()` 编译后运行。

### 3.6 `sico:script/http@0.1.0`

**裁决：可达，全链通。** 证据：

- intrinsic：`sico.http.request`（sico-ir `lib.rs:1562-1568`；checker `checker.rs:3387-3395`）。
- codegen：扫描臂 `"sico.http.request" => http=true`（`script_emit.rs:133`）；常量 `HTTP_INTERFACE`（canonical.rs:92）+ `http_instance()`（@1680）；import 分支 @1862-1866；lower @1949-1965。
- sico-package：`import == "sico:script/http@0.1.0"` → `network.connect`（`lib.rs:804-806`）。
- runner：`link_http` 注册 `sico:script/http@0.1.0`（`lib.rs:3199`）；CLI `--allow-net`（`main.rs`）。
- **compiled-from-source 证据：** `api_agent_pilot.rs:1`（M18 pilot：Sico 源执行 HTTP 三步流）+ `:11-48`（`compile_pilot()` 编译源后运行）。

### 3.7 `sico:script/http@0.2.0`

**裁决：可达，全链通。** 证据：

- intrinsic：`sico.http2.request`（sico-ir `lib.rs:1572-1578`；checker `checker.rs:3398-3406`）。
- codegen：扫描臂 `"sico.http2.request" => http2=true`（`script_emit.rs:134`）；常量 `HTTP2_INTERFACE`（canonical.rs:98）+ `http2_instance()`（@1374）；import 分支 @1867-1872；lower @1966-1982；http2 错误名表 @225-243。
- sico-package：`import == "sico:script/http@0.2.0"` → `network.connect`（`lib.rs:828-833`；STEP-0731 注明其身份来自独立包 `wit/script-http2-v0`，非 0.1.0 profile）。
- runner：`http2::link_http2` 注册（`http2.rs:336`）；CLI `--allow-endpoint`（`main.rs:136-139`）。
- **compiled-from-source 证据：** `http2_source.rs:1-3`（M14 STEP-0136：夹具编译 `tests/end-to-end/script-http2-request.sico`——纯源调 `sico.http2.request`——成 import `sico:script/http@0.2.0` 的 Component）+ `:16-93`（`compile_source()` + `source_emitted_http2_request_roundtrips()`）。

### 3.8 `sico:script/ui@1.0.0`

**裁决：可达，全链通。** 证据：

- intrinsic：13 个 `sico.ui.*`（sico-ir `lib.rs:1652-1722`，含 `poll_event` 的 `option<ui_event>` 特例 @1715-1722；checker `checker.rs` 同表 + `poll_event` 形状门 @2701）。
- codegen：扫描臂 `sico.ui.*` 13 项（`script_emit.rs:136-148`）；常量 `UI_INTERFACE`（canonical.rs:137）+ `ui_instance()`（@1515）+ `UI_IMPORTS` 表（@418）；import 分支 @1879-1885；lower @2003-2022；ui 错误名表 @266-289。
- sico-package：`import == SCRIPT_UI_INTERFACE_V1` → `script.ui`（`lib.rs:840-841`，常量 @91-93）。
- runner：`ui::link_ui` 注册 `sico:script/ui@1.0.0`（`ui.rs:587`），且**仅在渲染后端存在时**才注册（`lib.rs:2033-2040`，"honest 'UI backend unavailable'"）；CLI `--grant-ui`（`main.rs:69-70`、`main.rs:318-322`）。
- **compiled-from-source 证据：** `ui_source.rs:1-16`（M24 §8.6.1 STEP-0628：夹具编译 `tests/end-to-end/script-ui-window.sico`——纯源调 13 个 `sico.ui.*`——成 import `sico:script/ui@1.0.0` 的 Component）+ `:34-59`（`compile_source()`）；`ui_source.rs:8-9` 明言"whole chain source → IR → codegen → Component → runner → UI backend"。

---

## 4. env@1.2.0 最小诚实路线（slice plan）

最高价值缺口为 `env@1.2.0`（RFC-0062 能力臂 `env.read` 与 runner 链接、CLI `--allow-env` 均已就绪，只缺前端；且 env 与 process/fs-dir 共享同一前端补法，先做 env 即建立可复用样板）。

**前置合同裁决（必须先于任何代码）：** `env.wit` 的 `get` 签名是 `result<option<string>, env-error>`（`wit/script-env-v0/env.wit:66-71`）。Sico 源**没有** `option`/`some`/`none` 的表示——`option<ui-event>` 先例（canonical.rs:1644-1651）明言 `some`/`none` 均解析为空 pattern key、被判为不可达臂，`option` 类型不源可达。因此源可见绑定必须**扁平化**，如同 RFC-0055 的 picker（`option<string>` → `Text`，空串 = `none`）与 http-error → case-name Text。这是一个**契约设计决策，需 RFC-0062 修正案**（命名子句：`wit/script-env-v0/env.wit:41-96` 的 `interface env`，当前无任何"source binding"条款）。

### S0 —— RFC-0062 修正案：定义 env@1.2.0 源可见绑定（需 owner 门）

- **契约依据**：RFC-0062（env 表面）§未定义子句 + RFC-0055（picker 扁平化先例）+ RFC-0037（http-error case-name Text 先例）。
- **必须裁决**：五个 intrinsic 名（`sico.env.get`/`list-keys`/`platform`/`now-monotonic-ms`/`elapsed-ms`）；`option<string>` 的源侧扁平（推荐：`Text`，空串 = `none`，与 picker 一致）；`env-error` → case-name `Text`（推荐，与 picker-error/http-error 一致）；`platform-tag` 记录（`os`/`cpu`）的源侧表示（推荐：两段 `Text` 或一个源 record，需钉死，`env.wit:49-52`）。
- **退出测试**：修正案文本钉死上述决策并获 owner 接受；记录于 RFC-0062 修订历史。
- **涉及文件**：`docs/rfc/RFC-0062-*.md`（新增修订），不改产品代码。

### S1 —— intrinsic 签名（checker + IR，check 门通过、build 仍拒）

- **契约依据**：RFC-0062（修正案后）。
- **改动**：`crates/sico-semantics/src/checker.rs` `infer_stdlib_call`（@3292）追加 5 个 `sico.env.*` 签名条目；`crates/sico-ir/src/lib.rs` `intrinsic_signature`（@1480）追加同 5 条（IR `Type`，按 S0 钉死的源侧类型）。
- **退出测试**：checker 单测——`sico check` 对 `sico.env.get("K")` 给出正确类型；负例 `sico.env.bogus` 仍为类型化 unknown-callee 拒绝；`sico build` 仍拒绝（build 门尚未通，诚实 posture：check-pass/build-refuse 是中间态，不得静默放行）。
- **涉及文件**：`crates/sico-semantics/src/checker.rs`、`crates/sico-ir/src/lib.rs`。

### S2 —— codegen：canonical instance type + import 接线 + intrinsic lowering

- **契约依据**：RFC-0062（修正案）+ RFC-0055/RFC-0037 的 guest-boundary 扁平先例（canonical.rs 已手写 http2/picker/ui instance type）。
- **改动**：`crates/sico-codegen-wasm/src/canonical.rs` 新增 `ENV_INTERFACE = "sico:script/env@1.2.0"` 常量 + `env_instance()`（镜像 `env_instance_type()`，`env_corpus.rs:455` 已给出参照）+ import 分支（@1836-1904 旁）+ lower 接线（@1923-2085 旁）+ result-area 常量（对齐 `FS_RESULT_SIZE` @82 的先例）；`crates/sico-codegen-wasm/src/script_emit.rs` 扫描臂（@116-160）加 `sico.env.*` → `env=true`、`import_count`（@292-299）加 env 项、lowering 分派（@4294-4330）加 env 臂。
- **退出测试**：codegen 单测——产出的 Component 恰好 import `sico:script/env@1.2.0` 且 instance type 与 `env.wit` 一致；guest 调用路径到达 host `get`（可复用 `env_fixture_component()` 的结构断言）。
- **涉及文件**：`crates/sico-codegen-wasm/src/canonical.rs`、`crates/sico-codegen-wasm/src/script_emit.rs`。

### S3 —— 能力臂 + runner 链接：零改动（已有）

- **契约依据**：RFC-0062、STEP-0731（`lib.rs:834-839` 臂已落地）、ADR-0021 无关此处（env 无包含性）。
- **改动**：无产品代码；本切片是**验证**：S2 产出组件后，`capabilities_for_imports` 确实给出 `env.read`，`link_env` 确实被调用。
- **退出测试**：package 单测断言 `capabilities_for_imports(["sico:script/env@1.2.0"]) == {"env.read"}`（`crates/sico-package/tests/package.rs:434-454` 已有同类，补 env 正面断言）；runner 单测断言 prepare 后所需能力含 `env.read`。
- **涉及文件**：`crates/sico-package/tests/package.rs`（仅测试）。

### S4 —— 端到端 compiled-from-source e2e

- **契约依据**：RFC-0062（修正案）。
- **改动**：新增夹具 `tests/end-to-end/script-env-get.sico`（纯源调 `sico.env.get`/`list-keys`）；新增测试 `runner/sico-runner/tests/env_source.rs`（镜像 `http2_source.rs:16-93` 的 `compile_source()` + 运行）。
- **退出测试**：编译源 → 以 `--allow-env K` 运行 → granted 值往返正确；未 grant 键 → `denied`；RFC-0037 登记 secret 键 → `denied`（即使同时 allowlist）；非 UTF-8 值 → `none`（无损失转换）。
- **涉及文件**：`tests/end-to-end/script-env-get.sico`、`runner/sico-runner/tests/env_source.rs`。

### S5 —— 后端拒绝语料与支持矩阵（AGENTS 诚实性红线）

- **契约依据**：AGENTS.md §3"优先类型化拒绝，禁止隐藏回退"。
- **改动**：更新 sico-package `is_supported_capability`（@850-867，已含 `env.read`，零改动）+ 后端拒绝语料（`sico build` 对未知 `sico.env.*` 的拒绝诊断，保持稳定 span）。
- **退出测试**：拒绝语料测试红/绿（含 revert-red 证明，见 §7 验证纪律）。
- **涉及文件**：诊断/语料相关测试（在 S1-S2 落地时同步）。

**顺序依赖**：S0 → S1 → S2 →（S3 并行验证）→ S4 → S5。**S0 若被拒（owner 选择不扁平化 `option`），则整条 env 路线阻塞**，应改道走 `list-keys`/`platform`/`now-monotonic-ms`/`elapsed-ms` 四个无 `option` 函数先落地（它们无 `option`/record 表示问题，`platform` 记录仍需钉死）。

> 说明：`process@1.2.0` 与 `fs-dir@1.2.0` 的 route 与 env 同构，但各有一个额外决策点——process 的子进程 argv/env 可观测性与包含性（ADR-0021 D5）需在 S0 同批裁决；fs-dir 的 `open-read`/`open-write` 返回 stream resource（`sico:script/streams@0.1.0`，RFC-0060），其源侧绑定依赖 M9 stream resource 的源表示，需单列 RFC-0060 修正案。故先做 env 建立样板，process/fs-dir 各需一个前置修正案。

---

## 5. M10 process-* 可观测性推迟评估

**问题**：`ExecutionEvent` 是否应新增 `process-invoked` / `process-completed` / `process-refused` 三类 kind，以及代价。

**现状（schema）**：`crates/sico-observability/src/lib.rs`
- 标识 `EXECUTION_EVENT_SCHEMA = "sico.execution-event.v0"`（@26）。
- `ExecutionEvent` / `ExecutionEventPayload` 均 `deny_unknown_fields`（@156、@171）且要求 canonical JSON 往返（`validate_execution_event` @441）。
- **`kind` 是封闭白名单**：`validate_execution_event` @379-395 只接受 `accepted|started|generation-published|stdout|stderr|breakpoint|stopped|continued|cancellation-requested|terminal|fault|truncated|dropped`，其余 `InvalidIdentity("event-kind")`。
- **`cause` 是封闭白名单**：@403-411（`launch|guest|host|timeout|signal|client|debugger|overflow|internal`）。进程事件由 guest 发起，`cause = "guest"` 可复用，**无需新增 cause**。
- payload 无结构化进程字段：仅 `bytes_base64`（且 @399-406 限定 `kind ∈ {stdout,stderr}` 才能携带）、`message`（`MAX_MESSAGE_BYTES` 界，@414-418）、`breakpoint_id`、`terminal_class`、`dropped_events`（@172-183）。

**裁决：新增三类 kind 不是自由 add，是版本化合同变更，需 owner 门。** 理由：
1. `kind` 是**封闭值集**（@379-395）而非可追加枚举；`deny_unknown_fields` + canonical 往返（@441）使 schema 严格。仓库对"追加枚举"的先例（RFC-0052 A2）是**显式 append-only 声明 + owner 接受**（ui.wit:25-26），而 execution-event schema **没有**此类声明。
2. 方向性：旧事件对旧校验器不变（wire 兼容），但**新 producer → 旧校验器**方向，旧 `parse_execution_event` 会 `InvalidIdentity("event-kind")` 拒绝新事件。仓库单代码库部署下 producer 与 validator 同体发布，弱化该破坏性；但**契约语义**仍变（冻结 schema 身份的可接受值集增长）。
3. 结论：**在"追加 + owner 门 + 版本说明"框架下是 wire 兼容的合同变更；无 owner 门则不应改。** 推荐做法：S0 的 RFC-0062 修正案（或单独 RFC）同时为 execution-event 的 `kind` 集声明 append-only 并记版本说明，owner 接受后随代码切片落地；否则 bump schema 到 `sico.execution-event.v1`。

**redaction 穿入 RunState 的代价**：
- 基建已有：`EventRedactor` trait（@187-189）、`EventQueue::push_output<R>`（@466）、runner 的 `execution_events<R>`（runner `lib.rs:536`）与 `emit_channel<R>`（@613），DAP 用 `DapOutputRedactor`（`dap.rs:476`）。**redactor 是函数泛参，不存于 Store。**
- **缺口**：`RunState`（runner `lib.rs:1027-1070`）**无 redactor 字段、无 event-queue 字段**。要让 process host 闭包（`link_process` @703，具 `StoreContextMut<RunState>`）发事件，需：(a) `RunState` 增 redactor 字段；(b) 从 CLI/入口把 redactor 穿入 `RunState`（现入口把 redactor 作为 `execution_events`/`emit_channel` 的函数参数传递，无 Store 路径）；(c) `ProcessRunState` 增事件队列/ingress；(d) **argv/env 的脱敏策略**——payload 无结构化字段，argv/env 只能进 `message` 或**不发射**；default-deny 立场是"不发射 argv/env"（RFC-0061 只授权 allowlist，脱敏策略本身是个决策）。
- **corpus 旁路**：`run_captured_for_corpus`（`process_corpus.rs:25`）绕过 Store，事件断言需另设发射 seam。
- **代价评估：中等**——`RunState` 增 1 字段 + 闭包穿线 + provider 发射点 + 脱敏策略决策；**贵的是脱敏策略**（子进程什么可观测而不泄密）。

**推荐：DEFER（推迟）。** 理由：
1. **无可证 producer**：今日无编译自源组件能触达 process provider（§3.3），进程事件只能靠 hand-encoded 夹具验证，端到端不可证（诚实性红线：不得声称未跑过的证据）。
2. **合同变更前置无谓**：在源可达切片（§4）落地前，为一个无 producer 的事件集做 owner 门合同变更 + redaction 穿线，是把可推迟的成本提前到不可验证的时点。
3. **不损失**：推迟不丢任何东西——事件无现存 producer，推迟只影响"早观测"而不影响正确性。
4. **推进条件**：若 M10 的 gate 明确要求"进程可观测性证据独立于源可达性"，则可行——但必须 (a) 先获 owner 接受 `kind` append + 版本说明；(b) 脱敏策略 default-deny 落定；(c) 事件断言走 hand-encoded 夹具（标注证据级别为 hand-encoded-component），并把 (a)(b) 记入 RFC-0061 修订。

---

## 6. 未验证 / 范围外

- **未跑任何构建或测试**：本审计为只读代码审计，未执行 `cargo` 构建/测试（AGENTS.md §4 允许窄范围改动不机械跑全 workspace；本报告零产品代码改动）。所有证据为**代码与测试文件静态阅读**所得，非运行证据。
- **未验证**：`env_corpus.rs` / `process_corpus.rs` 的 runner 端到端实际运行结果（本审计只读文件，未复跑）；`fs_dir_corpus.rs` 的 reparse-point 行为依赖宿主权限（文件头 @7-18 已注明，本审计未复现）。
- **范围外（不修改）**：所有 `runner/sico-runner/tests/*` 与 `crates/*` 产品代码；`tools/verify.ps1` 未从 worktree 运行（其 `repoRoot` 硬编码主 checkout，见塔台轮次纪律）。
- **已知文档漂移（未修，属范围外）**：`env_corpus.rs:9-11` 与 `process_corpus.rs:12-13` 的头部注释仍称"sico-package 尚未映射 env@1.2.0→env.read / process@1.2.0 能力臂未映射"，与 STEP-0731（`crates/sico-package/src/lib.rs:834-839` 已落地）不符——**stale 注释**。应作为后续实现切片的清理项（修改 runner 测试属范围外，本报告只记录）。
- **WIT 一致性未深查**：`env.wit`（`wit/script-env-v0/env.wit:27` package `sico:script@1.2.0`）与 `link_env` 的 wire 名（`env_host.rs:387`）一致性按静态阅读确认（`get`/`list-keys`/`platform`/`now-monotonic-ms`/`elapsed-ms` 五函数对齐），但未用 `wit-parser` 做类型级校验（S2 切片应补）。
- **其他接口**：`sico:script/streams@0.1.0`、`sico:script/path-picker@1.0.0` 源可达但不在审计清单；`sico:user/*` 包导入（RFC-0039）与本审计正交，未评估其 host-provider 复用（其身份前缀硬编码为 `sico:user/`，天然不可用于 `sico:script/*` provider）。

---

## 7. 验证纪律（供实施轮参考）

- 实施轮（非本审计）必须遵守塔台轮次纪律：`RUSTUP_TOOLCHAIN=1.100.0-x86_64-pc-windows-msvc`；`runner/sico-runner` 为独立 Cargo workspace，命令以其目录为 cwd；不得运行 `tools/verify.ps1`（repoRoot 硬编码主 checkout）。
- 任何声称覆盖的测试须含 **revert-red 证明**：删除修复 → 测试红 → 恢复 → 测试绿；两命令两输出记入证据文件。
- 本审计未做 revert-red（无代码改动）。

---

*报告结束。* 本报告由 `reach-audit`（M35）编写，供塔台转为 slice plan。
