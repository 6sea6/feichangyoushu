# 当前开发状态与检查入口（2026-10-29）

本页是当前源码状态导航；早期原型文档中的“尚未接线/未启用”不能用于判断当前版本。开发根目录为 `D:\实验\1`，日常启动使用根目录 `启动斐常有数.cmd`。前端由 Vite 实时加载，后端修改后关闭窗口再启动；仅编译检查用 `migration/run-dev.ps1 -Build -Check`。日常不制作安装包。

| 模块 | 当前实现 | 本轮验证与边界 |
|---|---|---|
| 工作区与备份恢复 | SQLite 事务、备份预览/恢复、恢复前备份、失败回滚；恢复会更换进程会话身份，旧会话写入在锁内拒绝 | 独立目录恢复与并发旧写请求测试；没有向用户题库恢复数据 |
| 题目、题篮、错题 | 编辑/保存、题篮编排、冻结快照、错题笔记；共享保存 Promise、草稿保存/放弃/取消协调 | 实际 React 组件的隔离 IPC 测试，覆盖保存中输入、失败重试、迟到读取和退出 |
| 题目显示缓存 | 保存/删除定向失效，导入/填写刷新现题缓存，恢复重建界面会话；题篮最多四个并发读取 | 单题失败有终态及重试/移除；历史快照仍使用冻结内容 |
| 课程导入、填写与题库包导出 | 当前 Rust/Tauri 已有业务入口；保留校验、冲突和事务语义 | 前一轮性能及边界记录见下方链接；本轮验证变更事件与会话参数，不重复全库导出 |
| 打印与课堂导出 | 已有公共 HTML/DOCX/PDF 与课堂输出管线、制作 CLI | 本轮未更改排版算法，未重新进行 Word/WPS、触控或文档渲染验收 |
| 启动与检查 | 开发启动和通用 GNU 检查共用中文路径映射/链接适配 | 原生开发后端已编译；发行安装、升级、干净断网机器验收仍是独立工作 |

前端 `service.ts` 统一桌面业务通信。受保护的 17 个读取/写入命令显式带 `workspaceSession`；恢复以返回的新令牌切换会话并丢弃旧异步响应。题目版本号仍负责同一工作区内的编辑冲突，不能替代工作区会话令牌。旧 HTTP 分支保留兼容，不作为本轮桌面验收范围。

检查均使用合成或临时目录数据，禁止用开发用户题库做破坏性测试。按影响范围选择：

```powershell
pwsh -NoProfile -File migration/check.ps1 -Module State
pwsh -NoProfile -File migration/check.ps1 -Module Service
pwsh -NoProfile -File migration/check.ps1 -Module Core
pwsh -NoProfile -File migration/check.ps1 -Module Frontend
```

`State` 是真实 React/模拟 IPC 的草稿、会话及退出回归；`Service` 是路由、取消、任务状态及会话参数检查；`Core` 是恢复/学习记录/导出输入及 GNU 清理检查；`Frontend` 是 TypeScript 检查。`All` 只合并上述定向集合，不代表全项目测试。前端目录另提供 `npm run check:state`、`check:service`、`check:types`。

`migration/build.ps1 -Mode Test -Offline` 保留通用全量验证用途，GNU 路径适配与开发启动共用；不作为每次小修改的默认命令。状态 UI 检查需要本机 Edge 和 Playwright，依赖路径可由 `PLAYWRIGHT_NODE_MODULES` 指定。

- [六项改进验收](../qa/workspace-state-20261029/README.md)
- [导入导出性能验收](../qa/transfer-performance-20261029/README.md)
- [改进前模块审查](../qa/module-review-20261029/审查报告.md)（历史缺陷证据）
