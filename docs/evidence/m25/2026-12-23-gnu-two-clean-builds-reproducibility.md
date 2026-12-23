# M25 双次独立 Clean GNU Build 复现校验记录（2026-12-23）

- **干净提交 SHA**：`64ef4d441e6f9169c049d50354d4e055a55f1b7b`（`git status --short` 为空，未传 `-AllowDirty`）
- **证据主机**：`SUN-NOTE`（Windows x64）
- **工具链**：`1.100.0-x86_64-pc-windows-gnu`（MinGW-w64 `gcc.exe` 16.1.0 / `dlltool.exe` 2.46.0，WinLibs POSIX UCRT）
- **构建命令**：两次独立运行前均完整删除 `target\release`，然后执行：
  - Build A：`.\tools\release-windows.ps1 -SkipQualityGates -OutputRoot target\m25-repro-out-a`（4m 18s，exit 0）
  - Build B：`.\tools\release-windows.ps1 -SkipQualityGates -OutputRoot target\m25-repro-out-b`（4m 16s，exit 0）
- **说明**：本次使用 `-SkipQualityGates` 以避免重复跑 ~75 分钟的 M22 `selfhost_compiler`；非 M22 的 5 个 GNU 校验范围（`core` 121/121、`runner fast` 1/1+76/76、`ui` 29/29、`docs`、`match`）已于同日单独验证通过（见 [`docs/reports/m27-exit-audit-v1.md`](../../reports/m27-exit-audit-v1.md)）。`publishable` 保持 `false`。

## 1. 逐文件字节与 SHA-256 对比（Build A vs Build B）

| 文件 | 字节数 (A / B) | 一致 | Build A SHA-256 | Build B SHA-256 |
|---|---:|---|---|---|
| `sico-compiler-v0.1.0-x86_64-pc-windows-gnu.zip` | 4,254,458 / 4,254,458 | **YES** | `3f854bc365992f0a6be7c9a36c6d4d42a9e8240d237b283df03c969b96cef8d9` | 同左 |
| `sico-sdk-v0.1.0-x86_64-pc-windows-gnu.zip` | 38,563,342 / 38,563,342 | **YES** | `6ad958824d3e2583b35eae13b6a4943f75078b32a4b11ea2440386b38319e31b` | 同左 |
| `sico-registry-origin-v0.1.0-x86_64-pc-windows-gnu.zip` | 755,104 / 755,104 | **YES** | `805c492885060c408b673bf9416fdffcd45a72119ba66a07457ab9392aa5a217` | 同左 |
| `SBOM.spdx.json` | 160,784 / 160,784 | **YES** | `faec4488aa3b839c9745d934e8dc667846500bb5d14d3bd7bb47e4a4eab013c1` | 同左 |
| `RELEASE-NOTES.md` | 1,084 / 1,084 | **YES** | `3b773378e5fa5fe136ee619931c00efcf7812aeb78d0787080608419bed9c496` | 同左 |
| `registry-origin-manifest.json` | 387 / 387 | **YES** | `a8994d32244cc39680c803059597bc1c07bd3b40eea100ec443b2d9e80458f51` | 同左 |
| `DO-NOT-PUBLISH.txt` | 80 / 80 | **YES** | `83cb6fdcf454eeac58202ba1645f1106db1089d8e66d5b0e9e0e5d53db14dd1b` | 同左 |
| `sico-init-v0.1.0-x86_64-pc-windows-gnu.exe` | 38,592,512 / 38,592,512 | **NO** | `2b5bdb47607ae1a0b6027eae4ba4e0b110175e020cbb69eb8c659c5abd2bc60a` | `10ac6ef1b5b1a1c18ced04cb7adadd0882f9b9b2853bed0cd487d5d5d157a2d0` |
| `release-manifest.json` | 3,181 / 3,181 | **NO** | `bd328a01494857d9b942ee56181f2bfc5aa15471eb31b275a4d7de0971f69f69` | `0e243f90e83ecbc6fdd536f9ac4a563771aa5b324ee3313b63b6bbd3f3e2f6b4` |
| `SHA256SUMS` | 798 / 798 | **NO** | `7151d3db34fb2c2d429332687fe7828fd8fdf31bc07035a49a8afa37c0bdddb3` | `2cef02fc742647464e3ef4cbdecc5b6362daa470fd0629482e9860847c6c39bd` |

## 2. 差异根因定位（诚实结论：**7/10 逐字节一致，3/10 仅因安装器时间戳链式漂移**）

- 全部 **3 个发行 ZIP 包**（compiler / sdk / registry-origin）、`SBOM.spdx.json`、`RELEASE-NOTES.md`、`registry-origin-manifest.json`、`DO-NOT-PUBLISH.txt` 均 **100% 逐字节一致**。
- `sico-init-v0.1.0-x86_64-pc-windows-gnu.exe` 字节长度相同（`38,592,512 B`），首个差异位于偏移 `336`–`337`（PE/COFF header `TimeDateStamp`）及内嵌安装器打包头（偏移 `65540` 起）；其输入 `sico-sdk-*.zip` 本身逐字节一致。
- `release-manifest.json` 仅**单行**不同（`sico-init` 的 `sha256` 字段）。
- `SHA256SUMS` 仅**两行**不同（`sico-init` 与 `release-manifest.json`）。

## 3. 结论（修复前）

- 修复前在 `64ef4d4` 上为 **7/10** 逐字节一致，仅 `sico-init*.exe`（时间戳）及其链式摘要（`release-manifest.json`、`SHA256SUMS`）存在差异。

## 4. 修复后复测：**10/10 全资产逐字节一致**（`TOTAL_FILES=10 MISMATCHES=0`）

- **修复文件**：`tools/internal/package-windows-installer.ps1`
  1. 调用 `iexpress.exe` 前将 `sico-setup-bootstrap.ps1` 与 `sico-sdk-*.zip` 的 `LastWriteTimeUtc` 固定为 `1980-01-01T00:00:00Z`（与 `New-DeterministicZip` 一致），固定 CAB 内文件时间。
  2. 打包完成后调用无 `unsafe` 的 `SicoDeterministicPeNormalizer` 严格校验 PE 头与节区边界，清零全部 `52` 个 `IMAGE_RESOURCE_DIRECTORY.TimeDateStamp` 节点，重算并写回标准 PE `OptionalHeader.CheckSum`（`checksum=0x024E0F94`），随后完整通过真实 `initial install` → `upgrade` → `--version` → `uninstall` 验证。
- **复测条件**：在工作区含上述修复与 M21-3 修改的树上两次独立删除 `target\release` 后执行 `release-windows.ps1 -AllowDirty -SkipQualityGates`（Build A 4m 40s / Build B 5m 03s，`publishable=false`）；待提交后可在干净 SHA 上复验。

| 文件 | 字节数 (A / B) | 一致 | Build A / Build B SHA-256 |
|---|---:|---|---|
| `DO-NOT-PUBLISH.txt` | 114 / 114 | **YES** | `3df98f99f023292ff78efdefe54bc9c837ce976e2b5f00c9611b34a8e479a59c` |
| `registry-origin-manifest.json` | 387 / 387 | **YES** | `a8994d32244cc39680c803059597bc1c07bd3b40eea100ec443b2d9e80458f51` |
| `release-manifest.json` | 3,182 / 3,182 | **YES** | `483ea410ff82e6dbaf75f34a7bb97faed2200fbc7a4dd20ba65cdd72be7c7f09` |
| `RELEASE-NOTES.md` | 1,084 / 1,084 | **YES** | `3b773378e5fa5fe136ee619931c00efcf7812aeb78d0787080608419bed9c496` |
| `SBOM.spdx.json` | 160,784 / 160,784 | **YES** | `faec4488aa3b839c9745d934e8dc667846500bb5d14d3bd7bb47e4a4eab013c1` |
| `SHA256SUMS` | 798 / 798 | **YES** | `4276e94b6979c0e61e9f22ee93e9e53b95990165a6b74bb0b1dc94e73e66dc63` |
| `sico-compiler-v0.1.0-x86_64-pc-windows-gnu.zip` | 4,254,458 / 4,254,458 | **YES** | `3f854bc365992f0a6be7c9a36c6d4d42a9e8240d237b283df03c969b96cef8d9` |
| `sico-init-v0.1.0-x86_64-pc-windows-gnu.exe` | 38,625,280 / 38,625,280 | **YES** | `7e8c07eefe8d5150b8ab371923ce41f6bfd1035365cacc9d65c8d16a31d708b3` |
| `sico-registry-origin-v0.1.0-x86_64-pc-windows-gnu.zip` | 755,104 / 755,104 | **YES** | `805c492885060c408b673bf9416fdffcd45a72119ba66a07457ab9392aa5a217` |
| `sico-sdk-v0.1.0-x86_64-pc-windows-gnu.zip` | 38,594,035 / 38,594,035 | **YES** | `569ffb0017f7396e0214d3a9aa4dffe547da56c379a32815fbfd305e73c36de6` |

- **M25 v1.0 整体仍保持 `NO-GO`**（剩余两项外部前置：Windows Sandbox D1–D3、Authenticode 签名，以及提交后干净 SHA 正式候选）。
