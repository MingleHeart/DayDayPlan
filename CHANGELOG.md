# 版本记录

## [v0.2.0](https://github.com/MingleHeart/DayDayPlan/releases/tag/v0.2.0) · 2026-12-17

首个公开发布的 Windows x64 版本。下载 `Dayplan-v0.2.0-windows-x64.zip`，解压后运行 `dayplan.exe`。使用 Agent 时，可将同目录的 `dayplan-mcp.exe` 配置到 MCP 客户端。

### 功能

- 按项目管理计划、到期日期、工作记录和步骤。「临时代办」用于暂时未分类的计划。
- 通过太阳图标将计划加入或移出今天。引用保留原项目和到期日期，编辑与完成状态同步。
- 使用 **Ctrl + Alt + Space** 打开置顶快捷窗口。支持托盘常驻、可选开机自启和一体式标题栏。
- 提供 12 个本地 MCP 工具，包括 `set_plan_today`。桌面和 MCP 共用 SQLite 数据库。
- 可在设置页、Windows 文件属性和 MCP 初始化响应中查看版本号。

### 修复

- 为添加计划、创建及重命名项目等操作的确认按钮设置常态实色背景。

### 升级说明

已有开发版数据的用户请先退出桌面程序、停止 MCP 服务并备份 `%LOCALAPPDATA%\Dayplan` 或自定义的数据目录。首次打开时自动升级到数据库版本 2。请同时替换两个程序，旧版本无法打开升级后的数据库。
