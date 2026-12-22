# 数值与表格数据生态规划（NumPy / Pandas 对标包）

> - status: `in progress`（Phase D0 合同草案 `RFC-0066` 已入库待 owner 审阅；Phase D1 `sico:user/ndarray@1.0.0` 已提交 `b5e59bc`；Phase D2 `sico:user/csv-io@1.0.0` + `sico:user/dataframe@1.0.0` 已提交 `1d4813a`；Phase D4 外部桌面数据查看器 `Sico_Prism/apps/data-viewer/` 已落地并完成 3 张双进程确定性 PNG 目视审核；**不占核心 `M` 编号、不预留 `STEP` 号**）
> - governance: 依据 `ROADMAP.md` 2026-11-19 owner 裁决，数据科学/表格/数值包属于版本化包与外部生态轨（与 M17 vision 包同层），不进入语言核心语法，不阻塞 M25 v1.0 发布门。
> - relation: 复用 M14 的 Python oracle 验收模式与 M17 §2.3 的大二进制包/限额约束；与 `Sico Prism` / `ui@2` 保持单向消费关系。

## 1. 目标

在 Sico 的**能力安全沙箱 + Wasm Component 版本化包生态**之上，提供轻量、确定性、内存有界的数值数组（类 NumPy）与列式表格（类 Pandas）包，使 Sico 能承接常见的 ETL、评测汇总、日志分析、科学预处理与原生桌面数据查看场景，而不把动态类型或隐式 I/O 引入核心语言。

## 2. 核心设计约束（对齐 Sico 铁律）

1. **不进核心语法**：`NDArray`、`DataFrame`、`Series`/`Column` 均为版本化包接口（如 `sico:user/ndarray@1`、`sico:user/dataframe@1`、`sico:user/csv-io@1`），不新增核心语言关键字或编译器特例。
2. **零隐式 I/O 权限**：计算包默认**无**文件系统、网络、环境变量或时钟权限；CSV/二进制字节流由调用方显式读入后传入，避免“读 CSV 顺带拥有全局 FS 权限”。
3. **确定性与显式类型**：
   - 同输入字节 + 同包版本 → 跨平台逐字节一致（固定归约顺序，禁止无序并行浮点相加）。
   - 仅支持显式 `dtype`（`i64` / `u64` / `f64` / `bool` / `text`）与显式缺失值位图（`validity` bitmap），拒绝 Pandas 式隐式 `object` 混杂列和静默类型提升。
   - 默认拒绝隐式广播、链式就地修改副作用和静默 `NaN` 吞错；所有 `shape` 不匹配、除以零/非法域、维度溢出与 `limit+1`（行数/列数/字节数）均在分配前类型化拒绝。
4. **Python Oracle 验收模式**：
   - 复用 M14/M17 验收纪律：固定 Python `numpy` / `pandas` 版本仅作只读对比 oracle。
   - 每个算子配内容断言（而非只断言行数/shape）与显式容差标签（`exact-int` 或声明 `abs-tol`/`ulp`）。

## 3. 前置入口门（Entry gate）

| # | 条件 | 当前状态 |
|---|---|---|
| 1 | M14 应用级语言基线 GO | **已满足**（STEP-0141） |
| 2 | 包生态能安全携带中等规模二进制/数据资产（尺寸上限、分块摘要、有界加载，对齐 M17 §2.3） | **PARTIAL**（`crates/sico-package/tests/binary_carrying.rs` `internal-fixture` 已通过；跨宿主实测待补） |
| 3 | D0 数据布局与错误合同 RFC 经 owner 审阅接受 | **草案已就绪（`proposed`）** — [`RFC-0066`](../rfc/RFC-0066-data-array-dataframe-contract-v0.md) 待 owner 接受 |
| 4 | 可选加速 Host provider 需独立 ADR 与实机证据 | **按设计延后**（不影响纯 Sico 参考包） |

## 4. 分阶段规划

### Phase D0：数据合同 RFC 草案（已入库，待 owner 审阅）

- 已起草并登记 [`RFC-0066`](../rfc/RFC-0066-data-array-dataframe-contract-v0.md)（`proposed`）：
  - **`sico:user/ndarray@1.0.0` 合同**：规范 `SND1` 文本/字节线格式、行主序、`dtype`（`i64`/`u64`/`bool`，`f64` 显式保留并拒绝 `ndarray.unsupported-dtype`）、预分配上限（`MAX_NDIM=8`、`MAX_ELEMENTS=65536`、`MAX_BYTES=1048576`）。
  - **`sico:user/dataframe@1.0.0` 合同**：不可变列式 `SDF1` 格式（`schema` + 命名列 + `validity` 位图，区分 `null` 与空串）与预分配上限。
  - **拒绝矩阵**：维度溢出、`limit+1`、越界切片、`shape`/`dtype` 不匹配、除以零、空归约与非法输入。

### Phase D1：轻量数值核心（`sico:user/ndarray@1.0.0`，`i64`/`u64`/`bool` 已在工作区落地）

- 纯 Sico 包 [`packages/ndarray/ndarray.sico`](../../packages/ndarray/ndarray.sico)（零宿主权限、零递归、零编译器/Runtime 补丁），导出 19 个平坦标量/字节/文本函数（`RFC-0039` E8017）：
  - 构造与校验：`zeros`、`ones`、`arange`、`from_csv`、`validate`。
  - 视图与切片：`reshape`、`transpose`（2D）、`slice_1d`（1D 半开区间）。
  - 逐元素运算：`add`、`sub`、`mul`、`div`（向零截断）、`eq`、`lt`（无隐式广播与静默提升，全部 checked 算术）。
  - 归约与线性代数：`sum`、`min`、`max`、`dot`、`matmul`（确定性左到右行主序累加）。
- 端到端消费与验证证据（`internal-fixture` + `clean-room-consumer` 级组件消费，已提交 `b5e59bc`）：
  - [`tests/end-to-end/data-ndarray-consumer.sico`](../../tests/end-to-end/data-ndarray-consumer.sico) + [`crates/sico-cli/tests/ndarray_package.rs`](../../crates/sico-cli/tests/ndarray_package.rs)（双次编译逐字节一致 + `.sapp` 验签 + 真实 `sico build` + `sico-runner` 运行通过）。
  - [`tools/verify-ndarray-numpy-oracle.py`](../../tools/verify-ndarray-numpy-oracle.py)：`NDARRAY_NUMPY_ORACLE_OK numpy=2.5.1 tolerance=exact-int positive=50 negative=30`。
- **诚实延后项**：`f64`、`mean`、`std` 因当前 `sico-codegen-wasm` 尚未发射 `Float64` 而显式保留并拒绝（`ndarray.unsupported-dtype`），待编译器支持 `Float64` 后增补。

### Phase D2：轻量表格核心（`sico:user/csv-io@1.0.0` + `sico:user/dataframe@1.0.0`，已落地）

- 纯 Sico 包 [`packages/csv-io/csv_io.sico`](../../packages/csv-io/csv_io.sico)（零宿主权限、零导入、零递归、预分配边界校验），导出 5 个平坦函数（`RFC-0039` E8017，跨包返回统一为 `Result[Bytes|Text, Text]`）：
  - `validate`、`canonical_emit`、`get_cell`、`row_count`、`col_count`。
  - 严格 RFC 4180 解析/编码：拒绝非法 UTF-8、空输入、未闭合/裸露引号、列数不一致、越界单元格、超限单格/总字节数/行列数。
- 纯 Sico 包 [`packages/dataframe/dataframe.sico`](../../packages/dataframe/dataframe.sico)（不可变列式 `SDF1` 线格式，百分号转义与显式 `validity` 位图区分 `null` 与 `""`），导出 12 个函数：
  - `from_csv`、`to_csv`、`validate`、`select`、`filter_eq`、`filter_gt`、`with_column`、`sort`（稳定排序、null 置后）、`group_by`（`count`/`sum`/`min`/`max`，首见键顺序、跳过 null）、`join`（`inner`/`left`，重复键、null 不匹配）、`drop_null`、`fill_null`。
- 端到端消费与验证证据（`internal-fixture` + `clean-room-consumer` 级组件消费）：
  - [`tests/end-to-end/data-dataframe-consumer.sico`](../../tests/end-to-end/data-dataframe-consumer.sico) + [`crates/sico-cli/tests/dataframe_package.rs`](../../crates/sico-cli/tests/dataframe_package.rs)（双次编译逐字节一致 + `.sapp` 验签 + 真实 `sico build` + `sico-runner` 运行通过，1 passed / 1 ignored）。
  - [`tools/verify-dataframe-oracle.py`](../../tools/verify-dataframe-oracle.py)：`DATAFRAME_ORACLE_OK oracle=python-stdlib-csv-reference tolerance=exact-int positive=27 negative=16`（含空表、中文列名/内容、引号与换行、重复键、缺失值与 `limit+1` 拒绝矩阵）。
- **诚实说明与延后项**：本机未安装 `pandas`，因此对账脚本如实标注 `oracle=python-stdlib-csv-reference`（Python 标准库 `csv` + 纯 Python 列式参考实现），不宣称已跑 `pandas`；`f64` 与 `mean`/`std` 随 `sico-codegen-wasm` `Float64` 支持延后并显式拒绝（`dataframe.unsupported-dtype` / `dataframe.invalid-input`）。

### Phase D3：可选加速 Provider（ADR，按需）

- 若实测纯 Wasm 性能不足，参考 M17 §3.3 通过独立 ADR 引入隔离的 SIMD/BLAS/Arrow/Polars 风格 Host provider。
- 强制要求：显式授权、宿主侧预算执行、与纯 Sico 参考实现容差对照；未实测硬件不宣称加速。

### Phase D4：桌面数据应用联动（外部消费者，已落地）

- 已在外部消费仓库 `Sico_Prism` 新增 `apps/data-viewer/`（单向消费关系：`sico` 主仓库零反向依赖 `Sico_Prism`）：
  - 通过 `sico-lock.json` 固定签名包 `pkgs/csv_io.sapp` 与 `pkgs/dataframe.sapp` 的 SHA-256，在 `ui@2.0.0` 原生 Direct2D 三页签界面（`数据概览` / `分组统计` / `原始与校验`）与 fail-closed 错误视图中实时调用 `csv_io.validate`/`row_count`/`col_count`/`canonical_emit` 与 `dataframe.from_csv`/`validate`/`drop_null`/`filter_gt`/`sort`/`group_by`（零硬编码统计值、零宿主 I/O 权限）。
  - 由 `Sico_Prism/tools/export-data-viewer.ps1` 验证 default-deny（无 `--grant-ui` 实测 `exit=121`），并导出 3 张双进程 BGRA8 逐字节一致的 `960×640` 参考帧（`tab0-overview-terracotta-mica.png`、`tab1-grouped-cobalt-prism.png`、`error-invalid-csv.png`），均已完成目视审核。

## 5. 非目标

- 不复刻 NumPy / Pandas 全量数百个 API，不追求完整 SciPy 生态。
- 不把动态类型、隐式 I/O、自动联网下载数据或隐式 C/DLL 依赖引入 Sico。
- 不在缺乏实机基准与同口径对比前宣称与 NumPy/Pandas/Polars 性能持平或更快。
