---
title: "Project Configuration Specification"
doc_id: "FS-TECH-009"
product: "FirmwareSight"
version: "0.5.1"
status: "BASELINE"
owner: "Project"
last_updated: "2026-10-04"
---

# `firmwaresight.toml`

## Goals

- 可以进入 Git；
- human-readable；
- team policy 可复现；
- 不含 secrets；
- 相对路径优先。

## Draft

```toml
schema_version = 1

[project]
name = "motor-controller"

[artifacts]
required = ["elf", "bin", "map"]

[memory]
flash_budget = 262144
ram_budget = 131072

[version]
source = "git_tag"
pattern = "^v(?P<version>\\d+\\.\\d+\\.\\d+)$"

[release]
require_clean_git = true
require_release_notes = true

[diff]
flash_growth_review_bytes = 4096
ram_growth_review_bytes = 2048

[sbom]
enabled = false
```

## Rules

- unknown keys：warning in same major schema；
- invalid type：hard error；
- unsupported schema_version：hard error；
- config error 不允许被默认值悄悄覆盖。

正式 JSON Schema / TOML validation 在实现阶段冻结。


## v0.4 Unknown policy

Gate rule 不得把证据缺失静默当 PASS。

每个需要外部 evidence 的 rule 必须有明确：
`on_unknown = "review" | "block"`

UNKNOWN 是 finding state；`on_unknown` 只映射 effective severity，不改变 finding 的 UNKNOWN 事实。

Git 不可用时：
- artifact import/Analyze 继续；
- Git fields = Unknown；
- Git-dependent rule 按 `on_unknown` 处理。


## v1 冻结（P3 Release Gate，2026-09-29）

本节就是上面 “正式 JSON Schema / TOML validation 在实现阶段冻结” 等待的那次冻结。实现是
`crates/firmwaresight-project/src/config.rs`，契约是 `schemas/project-config.schema.json`
（`urn:firmwaresight:schema:project-config:1`），可直接复制的样例是 `examples/firmwaresight.toml`。

支持的形状（`schema_version = 1`）：

```toml
schema_version = 1

[project]
name = "motor-controller"

[artifacts]
required = ["elf", "map"]          # v1 词汇：elf | map | bin | hex，必须包含 elf

[memory]
flash_budget = 262144              # 省略 = 规则 N/A；= 0 是 hard error
ram_budget = 131072

[version]
source = "git_tag"                 # MVP 只有一个来源
pattern = "^v(?P<version>\d+\.\d+\.\d+)$"

[release]
require_clean_git = true
require_release_notes = true
release_notes_path = "RELEASE_NOTES.md"   # 必须 project-relative
# expected_commit = "<40 或 64 位小写十六进制>"
# expected_version = "1.2.3"              # 需要 pattern 里有 version 捕获组

[diff]
flash_growth_review_bytes = 4096
ram_growth_review_bytes = 2048

[gate]
unknown_evidence_review_count = 1

[gate.on_unknown]                   # v0.4 要求的每规则处置，落在这里
git_clean = "review"
commit_matches_release = "review"
version_match = "review"
flash_budget = "block"
ram_budget = "block"
baseline_growth = "review"
release_notes = "review"

[sbom]
enabled = false                     # 记录并警告，不产生任何规则
```

硬错误（退出码 2，绝不静默套用默认值）：不支持的 `schema_version`、TOML 语法错误、类型错误、
`on_unknown` 取 `review|block` 之外的值、`artifacts.required` 缺少 `elf` 或使用了词汇表之外的词、
预算为 0、绝对路径或 `../` 越界、无法编译的 `pattern`、`expected_version` 没有可用的 `version`
捕获组、`expected_commit` 不是完整 Git object id、空的 `project.name`。

警告（继续求值）：major 1 的未知键（按 `memory.tcm_budget`、`gate.on_unknown.quantum_check` 这样的
点号路径列出）、`artifacts.required` 重复项、没有 `version` 捕获组的 `pattern`、
`[sbom] enabled = true`。诊断码：`ERR-CONFIG-7001..7008`。

保存规则：先验证再落盘；写同目录临时文件、读回比对，再 rename 替换，因此失败的保存不会留下 0 字节
配置；未知键无法保留时以 `ERR-CONFIG-7007` 拒绝写入，而不是悄悄删掉用户写过的东西。保存会从已验证
的模型重写文件，注释不保留 —— Release 页面在写入前必须把这一点说清楚。`schemas/project-config.schema.json`
关闭每个对象，而运行时的未知键仍是警告：契约描述已文档化的形状，加载器负责让新配置不破坏旧构建。

政策指纹哈希的是语义（`firmwaresight-core` 的 `canonical_policy_text`），不是注释或键序：同样的值
产生同一个 `policy_sha256`，任何改变求值的改动都会改变它。

`[release] require_clean_git` 与字节身份（`ADR-0028`）：Release Notes 的 digest 是磁盘上那份字节的
SHA-256，LF 与 CRLF 因此是两份不同的 evidence，Gate run id 与 release id 会随行尾一起移动。
`require_clean_git = false` 是有效的项目显式选项，产品不把它强制为 `true`；但它允许上面的身份移动在
`git.clean` 不 BLOCK 的情况下发生，所以这句话必须与开关一起被读到（也写在 Diagnostics 的 payload 里）。
需要字节稳定的项目应在**自己的仓库**里用 `.gitattributes` 固定 release 文件；FirmwareSight 不修改
`.gitattributes`，也不写被分析的项目目录（`AGENTS.md` §7）。

## D10c-1 落地（2026-12-01，`ADR-0045` D1）：`[[images]]`

一个提交产出多个镜像时，`firmwaresight.toml` 可以声明一个可选的 `[[images]]` 数组。`schema_version` 仍是 1，这是同一 major 内的加法：
- 不写 `[[images]]` 的配置，加载结果与以前完全一样；
- 写了的配置，旧版本加载时只多出一条 `images` 未知键警告。

```toml
[[images]]
name = "res-default"                         # 配置名：1–64 个 A–Z a–z 0–9 . _ -，在本文件内唯一
elf = "build/res-default/firmware.elf"       # 必填，相对于 root 的布局
map = "build/res-default/firmware.map"       # 可选
flash_budget = 229376                         # 可选，> 0；只用于 D10c-2 的 gate --images
ram_budget = 65536                            # 可选，> 0

[[images]]
name = "bootloader"
elf = "build/boot/boot.elf"
```

- **路径是布局，不是位置。** `elf` 与 `map` 相对于运行时给的根目录解析（`--root`，默认项目目录；diff 的旧树是 `--base-root`），同一份配置因此能描述新旧两棵构建树。路径规则与 `release_notes_path` 相同：不得是绝对路径，不得用 `../` 越界。
- **硬错误（退出码 2）：**
  - 超过 32 个条目（`MAX_IMAGES`）；
  - 名称不合法或重复；
  - 缺少 `elf`；
  - 绝对路径或越界路径；
  - 两个条目放置后指向同一个 ELF；
  - 预算为 0。

  错误信息都带条目下标，例如 `images[0].name`。
- **警告：** 条目内的未知键按点号路径列出，例如 `images.signing_key`。
- **不进政策指纹。** 镜像是布局，不是 Gate 政策：声明或修改 `[[images]]` 不改变 `policy_sha256`。
- **保存会保留。** Release 页面保存政策时会原样写回每个条目（`a_policy_save_keeps_every_image_entry`）。
- **条目名也是配置名。** 它是 ADR-0044 provenance 里最弱的一个配置来源：镜像自带的 `config=` 与显式的 `--config` 都优先于它。镜像自称的配置若与它被放置的条目不符，结论是 STALE（`ADR-0045` D5，ADR-0044 D3 的修订）。
- 契约：`schemas/project-config.schema.json` 的 `images` 数组，条目对象是 closed 的。

## D12 落地（2026-12-23，`ADR-0047`）：`firmwaresight-accepted.toml`

可选文件，与 `firmwaresight.toml` 同目录，只由 `fwsight gate` 读取。它记录有人已经接受的增长 REVIEW；没有这个文件时，Gate 的结论与以前相同。它不是政策，不进政策指纹，桌面端与 `release prepare` 都不读它。

```toml
schema_version = 1

[[accepted]]
rule = "diff.growth"                                             # 只有这一条规则可以接受
flash = { base = 122760, target = 124008, threshold = 1024 }     # 单位是字节；写超过阈值的那一侧：flash、ram 或两者
by = "Project owner"                                             # 谁接受的
date = "2026-12-15"                                              # YYYY-MM-DD
reason = "UART P1/P2: version and table fingerprint"             # 为什么
# image = "res-default"                                          # gate --images 时必填，写 [[images]] 的名称
```

- **数字必须完全一致。** 超过阈值的每一侧，`base`、`target`、`threshold` 都要与本次运行相同，也不能多写或漏写一侧。换了基线、多一个字节或改了阈值，都是新的 REVIEW。
- **`by`、`date`、`reason` 是 Declared**：FirmwareSight 无法核实，输出里会写明 “declared”。真正的审计记录是 Git，所以这个文件要提交，不要写进 `.gitignore`。
- **硬错误（退出码 2，在读取任何镜像之前）：**
  - TOML 语法或类型错误、不支持的 `schema_version`；
  - 任何未知键。这一点与 `firmwaresight.toml` 不同：以后的版本可能增加收窄条目的键，忽略它会接受得比作者想的更多；
  - `by` 或 `reason` 为空（没有任何字母、文字或数字也算空），`date` 不是存在的日期；
  - 没有写任何一侧，或写下的数字并没有超过阈值；
  - `image` 不是合法的镜像名称；
  - 两个条目接受同一件事；
  - 超过 64 个条目或 64 KiB。
- 诊断码：`ERR-CONFIG-7009`（文件存在但无法读取）、`ERR-CONFIG-7010`（内容无效，带条目下标，例如 `accepted[0]`）。
- 契约：`schemas/project-accepted.schema.json`（`urn:firmwaresight:schema:project-accepted:1`）。
