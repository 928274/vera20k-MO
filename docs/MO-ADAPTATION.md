# MO 适配分支说明

本仓库（`928274/vera20k-MO`，分支 `mo`）是 [YuriPlanet/vera20k](https://github.com/YuriPlanet/vera20k)
的下游 fork，目标是在 VERA20K 重写引擎上运行 Mental Omega MOD。
它不是上游的功能分支：所有差异都集中在「让 MO 的资源与规则能被正确加载和运行」，
引擎本身的通用能力仍持续跟随上游。

## 与上游的关系

| 项目 | 值 |
| --- | --- |
| 当前合并基线 | `e60c34b83`（两次 merge：`c501635d2` 到 `3a05cc27d`，`61c10c66b` 到 `e60c34b83`） |
| 上一次 rebase 基线 | `f5a28350f` |
| 本次整合方式 | `git merge --no-ff upstream/main`，保留双方历史，不改写已推送历史 |
| 上游相对旧基线 | 29 个提交，196 文件，+8772 / −1631 |
| 本 fork 特有 | 10 个提交，76 文件，+3242 / −262 |

整合时 16 个双方都修改的文件中 13 个自动合并成功，3 个内容冲突
（`docs/ini-directives.md`、`src/rules/ini_directives.rs`、`src/rules/ini_parser.rs`），
全部集中在 INI 语法层，解决方式见下文「与上游功能重叠的部分」。

## 本 fork 特有的 10 个提交

| 提交 | 类别 | 内容 |
| --- | --- | --- |
| `bad857e1e` | 规则 / INI | 散文件根加载、`[#include]` 重复追加键、`[CHILD]:[PARENT]` 继承、`NOSTR:`、根选择、13 色 skirmish 颜色、双模式指针、数字血量调色板回退、Sight 上限 |
| `335cfbbb1` | 模拟 / 玩法 | Ares `Convert.Deploy`、`NoAmmoWeapon`、`CloningFacility`、`InitialPayload`、中立建筑占领、`PoweredSpecial`、SHP 建筑炮塔、BGM 自动播放、八角形视野 |
| `139ebdb70` | 渲染 / 表现 | 军衔 insignia 图集按名绑定、MCV 部署调色板、炮塔 slot 9 绘制、自定义指针、围墙阵营色烘焙 |
| `a458a396f` | 应用接入 | CnCNet 启动链路、音频失败回退、架构守卫 pin 表、新增 SHP 炮塔/自定义调色板文档 |
| `47db8fe33` | 编译修正 | 适配上游签名变更（建筑动画 slot、指针枚举、软件光标） |
| `4a4831376` | bug 修复 | 矿石/宝石不可见：恢复 overlay sprite key 的 tiberium 分支 |
| `7601b8870` | bug 修复 | 建造厂开局 build-up 反复播放：落地后立即 apply Idle body |
| `fb24e3031` | bug 修复 | 超级武器 `SW.ShowCameo=no` 缩略图泄漏；武器 `Anim=` / 弹头 `AnimList=` 恢复 Find-or-Allocate |
| `1bc3b4bd3` | 清理 | 删除临时的 `Script=` 兼容骨架（no-op 桩，非引擎能力） |
| `1c886ec85` | 清理 | 文档与测试中的具体 MOD 名称泛指化为中性命名 |

## 上游没有、必须保留的适配点

以下能力在上游 `c8a3c916d` 中不存在（按符号检索确认），是本 fork 存在的主要理由：

- `ares_tolerant_root_is_usable`：容忍 AI/规则根文件中的悬空引用，否则 MO 无法进入游戏。
- `expandmo##.mix` / `thememo.ini` / `artmo` / `aimo` 根加载与根选择。
- `SkirmishColorMode::MENTAL_OMEGA`（13 色）。
- Sight 上限放宽（`VisionConfig::reveal_radius_max`）与八角形视野分支。
- BGM 自动播放、CnCNet 启动链路、SHP 建筑炮塔、军衔 insignia、围墙阵营色、
  中立磁能球体等 MO 玩法与表现适配。
- 三个游戏 bug 修复（矿石、建造厂、cameo / 武器动画列表）。

### 已由上游运行时实现接管的旧适配

以下能力不要再恢复 MO 早期的 Cargo-feature 分支，否则可能重复执行：

- `Convert.Deploy`：`ares_techno_type` + `unit_simple_mission_unload`。
- `NoAmmoWeapon` / `NoAmmoAmount`：`techno_combat().ammo()` 的运行时选择。
- `InitialPayload`：Unlimbo/Place 后的 `create_ares_initial_payload()`。
- `CloningFacility`：出厂尾部的 `kick_out_ares_clones()`。
- MO `SpySatSpecial`：上游 Ares `PsychicReveal` handler 负责按点击位置揭图。

## INI 语法层：已改为只以上游为准

上游 `56fa9bb59 "Ares INI syntax: += keys, [Child]:[Base] sections and later-wins keys (#4130)"`
在解析层新增了 `src/rules/ini_ares_syntax.rs`：`+=` 展开成 `var_<n>` 键，
`[Child]:[Base]` 继承与 later-wins 重复键在 `IniFile::from_str/from_bytes` 统一处理。
本 fork `bad857e1e` 早期也实现过同一套语法（`APPEND_KEY`、`physical_entries()`、
`apply_ares_section_inheritance`），曾短暂与上游并存；**现已全部移除**，
`ini_parser.rs` / `ini_directives.rs` / `docs/ini-directives.md` 恢复为纯上游版本。

移除前逐条核对，四条路径均由上游完整覆盖，无功能缺口：

| 路径 | 上游机制 |
| --- | --- |
| `[#include] +=` | `load_fresh` / `load_into` 把 `+` 展开成 `var_<n>`，`include_list()` 遍历全部 stored value |
| `[CHILD]:[PARENT]` | 两个 arm 都执行 `pre_process` + `copy_section`；`load_into` 用 `LiveSectionIndex::resume(ini)`，父段可来自先前的 include 文件 |
| `+=` 类型注册表 | 展开成 `var_<n>` 后，`allocate_explicit_family()` 的 `keys()` + `read_string(key,32)` 读到全部条目，顺序由 `key_order` 保证 |
| later-wins 重复键 | `put_string` 原生处理 |

`native_processing.rs::allocate_explicit_family` 里本 fork 的 Ares/Phobos `+` 键
特殊分支也一并删除（该文件其余 MO 适配保留）。本 fork 新增的 5 个 INI 相关测试
仍保留，断言在上游实现下依然成立。

**当前行为**：上游已删除 Cargo `ares` feature，Ares INI 语法改由每局 Rules 的
运行时 `ares_way()` 判定；构建时只保留 `phobos` feature，不能再传 `--features ares`。
**v0.3.8 起 `IniProfile::Mo` 已由上游删除**，只剩 `yr / auto / custom`：真机
`config.toml` 用 `profile = "custom"` 显式写出旧 MO 预设的
`rulesmo.ini` / `artmo.ini` / `aimo.ini` / `soundmo.ini` / `evamo.ini` /
`theater_suffix = "mo"` / `thememo.ini` / `BATTLEMO.INI` / `MISSIONMO.INI` /
`MAPSELMO.INI`。存档名也由上游 `ArchiveNames` 数据驱动；本 fork 在
`assets::asset_manager::install_archive_names` 里对「没有选中 Mod、MO 直接装进
游戏目录」的场景补跑一次 `numbered_mod_resources::discover`，只采用解析出的
`expandmo` 存档名，不改 host 的 INI 根、客户端目录或 Ares 要求。否则 v0.3.8
只会对 `Mods/` 下被选中的 mod 做发现，本安装会退回 `expandmd##.mix`。

仍属本 fork 独有的 INI 能力在别的文件，未受影响：`ares_tolerant_root_is_usable`
（悬空引用容忍）、`expandmo##.mix` / `thememo.ini` / `artmo` / `aimo` 根加载与根选择。

## 构建与部署

必须禁用默认 feature；Ares 与已移植的 Phobos 部分已在所有构建中编译，由运行时 Rules
开关选择行为（v0.4.8 起 `ares` / `phobos` 都不是 Cargo feature，传入会直接报错）：

```sh
cargo build --release --no-default-features --bin vera20k
```

Windows 构建与部署统一使用 `bash scripts/build-mo.sh`。脚本固定 MSVC 14.44 /
Windows SDK 10.0.26100.0 的工具链环境，产物为 `target/release/vera20k.exe`，并在替换
游戏目录中的 exe 前保留备份。编译收尾若出现 `reg.exe` 被安全策略拦截，属于编译完成后的
磁盘检查，不影响产物。

## 脚本化扩展层（阶段 0a → 2a）

为「模组用脚本写行为、不必 fork 引擎」预留的引擎能力，首个目标是完整复刻一份
多幕蓄能演出脚本。设计与分阶段路线见 **`docs/scripting-extension.md`**。

- 已交付：`src/sim/scripting.rs`（`Script` trait、`ScriptEvent` / `EventMask`、
  `ScriptContext` + `SimCommand` / `LaserBirth`、`ScriptStateStore`、`ScriptRegistry`）、
  `Simulation::script_states` 字段（`#[serde(default)]`，存档兼容）及单元测试。
- 架构：扩展点位于 sim 层，表现副作用通过 `LifecycleOutput` 指令下发，保证确定性。
- **阶段 0b 已完成**：`src/sim/scripting/runtime.rs` 在 `advance_master_frame` 的固定
  位置按 stable-id 顺序派发 `Update`；`fold_state()` 末尾把 `script_states` 纳入 state
  hash；`app/initialize.rs` 启动时发现脚本目录并输出诊断日志。
- **阶段 1 已完成**：`src/sim/scripting/gbion.rs` 迁移了四幕蓄能演出
  （旋转激光 → 蓄力 → 3×3 光柱 + 蓝色照明 + 主波 → 结束）；`Detonate` 命令复刻
  `BulletClass::DetonateAtCoord`，动画/音效/震屏/冲击光都来自弹头自身；触发对齐
  原版（地震炮同目标命中 2 次 / 锁定飞行目标 60 帧），锚点跟随目标、绝不回落自身。
- **阶段 2a 已完成（本轮）**：演出搬到
  **`<游戏目录>/vera20k/DynamicPatcher/GBIONIonShowScript.rhai`** —— 文件名即
  `[Unit] Script=` 绑定名，保存文件后重新造一个单位即生效，不用重编译。
  解释器是纯 Rust 的 `rhai`，宿主 API 为 `laser` / `laser_rgb` / `detonate` /
  `damage` / `flash` / `superweapon` / `log` 与几何辅助 `ring_point` 等；
  状态仍是 `ScriptState` 的 JSON，照旧存档与进 hash。文件缺失或有语法错误时
  自动回落到内置原生版。
- **注意：注册表现在非空，派发器每帧会遍历实体**，不再是零开销。

## 上游构建修复

早期 `--no-default-features --features ares,phobos` 下的 RMG re-export 问题已随上游
构建特性调整失去现实意义：当前不存在 Cargo `ares` feature，v0.4.8 也不存在
`phobos` feature，标准 MO 构建为 `--no-default-features`。不要再恢复旧 feature 门控或重复实现；应由
运行时 `ares_way()` / `RuleSet::ares()` 决定行为。

## 已知待验证项

- 上游本次新增的 Tunnel 地下移动、Carryall 吊运、色觉滤镜、DX12 只读着色器修复等
  功能，尚未在 MO 环境下实测。
- INI 语法层已改为只以上游为准，需实测 `[#include] +=`、类型注册表 `+=` 与
  `[CHILD]:[PARENT]` 在真实 MO 数据上行为一致（静态核对已通过）。
- 后续每次合并上游时，需重新检查上表「上游没有、必须保留的适配点」是否被上游吸收，
  一旦上游原生支持，应删除本 fork 的对应实现。
