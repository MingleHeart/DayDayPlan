# 日程簿 · Dayplan

一款 Windows 本地计划工具。按项目整理工作，给每项计划拆分步骤、记录进展，再把当天要做的事集中到「今天」。无需登录，数据保存在本机 SQLite 数据库中。

[下载 Windows x64 版](https://github.com/MingleHeart/DayDayPlan/releases/latest) · [版本记录](CHANGELOG.md) · [MIT 许可证](LICENSE)

## 快速开始

1. 从 GitHub Releases 下载对应版本的 `Dayplan-v0.4.0-windows-x64.zip`，解压到固定目录，例如 `C:\Apps\Dayplan`。
2. 运行 `dayplan.exe`。首次使用可在左侧「项目」旁点加号创建项目，或先记入「临时代办」。
3. 输入计划后按 Enter。点开计划标题，可修改所属项目、到期日期和工作记录，或拆分步骤。编辑后点击「保存计划」。
4. 点击计划旁的太阳图标即可加入或移出今天。按 **Ctrl + Alt + Space** 可随时打开置顶小窗，查看未完成项或快速记下一条计划。

只有使用 Agent 时才需要 `dayplan-mcp.exe`。它由 MCP 客户端启动。

### 如何核对下载文件

下载同一版本的 `SHA256SUMS.txt`。在下载目录打开 PowerShell，比较以下命令的输出和校验文件中的 ZIP 摘要。

```powershell
Get-FileHash .\Dayplan-v0.4.0-windows-x64.zip -Algorithm SHA256
```

## 日常操作

| 操作 | 效果 |
| --- | --- |
| 在项目中添加 | 新计划归属当前项目，默认无到期日期 |
| 在「全部计划」中添加 | 归入「临时代办」 |
| 在「今天」或快捷小窗添加 | 默认今天到期，小窗可另选所属项目 |
| 点击太阳图标 | 切换今天是否显示，图标高亮代表已加入 |
| 删除项目 | 其中的计划和步骤保留，计划移入「临时代办」 |
| 删除计划 | 确认后删除原计划、步骤和该计划的全部历史 |

「今天」默认列出今天到期以及已逾期且未完成的计划。它引用原计划，各视图中的编辑、步骤和完成状态同步。手动加入或移出只影响本地当天的显示，原项目和到期日期保持不变。次日重新按到期规则判断。

### 按项目查看计划

「全部计划」、各项目和「临时代办」只列出未完成的计划。勾选完成后，可在「已完成」中按项目查看。取消勾选后，计划会重新出现在原项目和「全部计划」中。点击计划标题可查看或编辑工作记录和步骤。

两页都按侧栏的项目顺序分组，只显示有对应计划的项目。点击项目标题行可展开或折叠，旁边的数字表示组内计划数。两页分别记住本次运行中的折叠状态。在「全部计划」添加计划会展开「临时代办」。

### 查找「今天」的历史记录

从 v0.3.0 起，在侧栏点「今日历史」，可查看曾出现在「今天」中的计划，按本地日期从新到旧排列。

1. 点击「全部日期」，选择起止日期，或选「今天」「昨天」「近 7 天」「近 30 天」。起止两天都包含在内。
2. 输入项目名、计划标题、工作记录、步骤名或步骤记录中的关键词，按 Enter 或点「查找」。
3. 每页最多显示 20 条记录。点「重置」清除关键词和日期限制。

每项计划每天保留一份只读快照。当天加入后，保存的修改会同步到快照。移出时保留当时的记录，再次加入会更新同一天的快照。后续日期的修改不会改写之前的快照。**删除原计划会连同历史一起删除。**

桌面程序运行时会在跨日后记录当天清单，MCP 服务也会在打开数据库、读取计划或修改计划时记录。没有运行或访问的日期不会自动补齐。旧版仅保留每个计划最近一次手动选择的日期。升级时能确认的过去加入记录会标明「旧版加入记录」，内容和完成状态取自升级时。

### 窗口和后台运行

- 拖动标题栏空白处移动窗口，双击可最大化或还原。快捷键被占用时，可点主窗口右上角的「快捷计划」。
- 关闭主窗口后可从 Windows 通知区域恢复。单击托盘图标打开主窗口，右击可打开快捷计划或退出。
- 在「设置」中可查看当前版本、点击「项目仓库」链接打开 GitHub，或开启登录 Windows 时在后台启动。移动程序后，请在新位置重新开启自启动。
- 要完全退出，请使用托盘菜单或「设置」中的「退出日程簿」。

## 数据和升级

数据默认保存在 `%LOCALAPPDATA%\Dayplan\plans.sqlite3`。可通过环境变量 `DAYPLAN_DB` 指定其他数据库的绝对路径。希望通过 Agent 编辑同一份计划时，请为桌面应用与 MCP 服务使用相同路径。

升级前，退出桌面应用并停止 MCP 服务，再复制数据库目录备份。解压新版并同时更新两个程序。v0.4.0 与 v0.3.0 均使用数据库版本 3。从 v0.2.0 升级时，首次打开会自动迁移数据库，保留项目、计划、工作记录和步骤。v0.2.0 无法打开迁移后的数据库。

## 接入 Agent

MCP 服务通过标准输入输出交换 JSON-RPC 消息。支持协议版本 `2025-11-25`、`2025-06-18`、`2025-03-26` 和 `2024-11-05`。连接的 Agent 可读取和修改计划，请只向希望授权的客户端注册。

使用 Codex CLI 时，在解压目录运行以下命令。

```powershell
codex mcp add dayplan -- (Resolve-Path '.\dayplan-mcp.exe').Path
```

支持 `mcpServers` 的客户端可参考以下配置，按实际安装位置调整路径。

```json
{
  "mcpServers": {
    "dayplan": {
      "command": "C:/Apps/Dayplan/dayplan-mcp.exe"
    }
  }
}
```

| 操作 | MCP 工具 |
| --- | --- |
| 管理项目 | `list_projects`、`create_project`、`rename_project` |
| 查询历史快照 | `search_today_history` |
| 查询计划 | `list_plans`、`get_plan` |
| 修改计划 | `create_plan`、`update_plan`、`set_plan_completed` |
| 调整今天的显示 | `set_plan_today` |
| 管理步骤 | `add_step`、`update_step`、`set_step_completed` |

调用 `set_plan_today` 时传入 `plan_id` 和布尔值 `included`。传 `true` 加入，传 `false` 移出。`list_plans` 接受 `today_only: true`，返回计划中的 `in_today` 标识当日是否显示。更新记录前先读取现有内容，避免覆盖其他字段。

`search_today_history` 可选参数为 `start_date`、`end_date`（YYYY-MM-DD）、`keyword`、`limit`（默认 30，范围 1 至 100）和 `offset`（默认 0）。返回 `entries` 和 `has_more`。其中 `day` 是记录日期，`legacy` 为 true 表示内容取自升级时，`plan.in_today` 表示记录时是否仍在当天的清单中。

## 从源码构建

桌面端采用 Rust、GPUI Kit 和 GPUI Component，使用内置 SQLite。准备 Windows x64、Rust MSVC 工具链、Visual Studio C++ Build Tools 和 Windows SDK。在仓库根目录执行以下命令。

```powershell
cargo test --locked --lib
cargo build --release --locked --bins
```

输出为 `target\release\dayplan.exe` 和 `target\release\dayplan-mcp.exe`。构建脚本从 `assets/dayplan.svg` 生成多尺寸图标，从 `Cargo.toml` 读取版本号。只需要 MCP 服务时可运行 `cargo build --release --locked --no-default-features --bin dayplan-mcp`。

## 许可证

本项目采用 [MIT 许可证](LICENSE)。发布包中的 `THIRD_PARTY_NOTICES.txt` 列出第三方组件及许可信息。
