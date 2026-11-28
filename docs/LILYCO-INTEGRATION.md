# yuzu-engine × Lilyco 接入（MVP）

- **日期**：2026-11-29
- **代码**：`crates/yuzu-lilyco`（新增 workspace 成员）
- **定位**：Lilyco 是**控制面/游戏库/会话管理**，不是 CLI 启动器；播放器仍是 `web/` 的 WASM + yuzu-server。
- **依赖**：`lilyco = 0.3.1`（crates.io，features = `web`）；`yuzu-server`（本地资源服务）。

---

## 1. 能力总览

| 能力 | 实现 |
|---|---|
| 四端 | 同一个 `Registry` 自动分派 CLI / TUI（可选）/ Web GUI / MCP |
| 游戏库 | `library` 命令扫描 XP3/APK，返回 `Component::Table` |
| 会话启动 | `play` 启动本地 yuzu-server，返回播放器 URL |
| 会话列表 | `sessions` 列出当前进程内会话 |
| Web GUI | `--gui` 打开 shadcn 控制台；`?cmd=` 切换命令；SSE 进度 |
| MCP | `--mcp` 自动暴露 tools/list、tools/call、progress、resources |
| 安全分级 | `library`/`sessions` = T0 只读；`play` = T1 confirm |
| AI Web 端点 | `/llms.txt`、`/.well-known/agent.json`、`/openapi.json` |

---

## 2. 命令

```bash
# 注册表清单（Agent/CI 可消费）
cargo run -p yuzu-lilyco -- --schema

# 游戏库（CLI）
cargo run -p yuzu-lilyco -- library --dir /path/to/data --json

# Web GUI（默认 4301；见 §5 端口）
cargo run -p yuzu-lilyco -- --gui

# MCP stdio（AI Agent 直接调用）
cargo run -p yuzu-lilyco -- --mcp

# 启动本地会话（CLI/GUI 人类交互面；MCP 默认拒绝 T1）
cargo run -p yuzu-lilyco -- play \
  --data /path/to/data --web-dir web --port 4300
```

### 参数

- `library --dir <dir>`：扫描一层 `*.xp3` / `*.apk`。
- `play --data <dir> --web-dir <dir> --port 4300`：启动 yuzu-server，返回 `http://127.0.0.1:<port>/`。
- `sessions`：列出当前 Lilyco 进程内的会话（进程重启后清空）。

---

## 3. 已验证

| 验证 | 结果 |
|---|---|
| `--schema` | 3 个命令：library（read_only）、play（confirm）、sessions（read_only） |
| `library` CLI | 千恋万花数据目录 → 9 个 XP3，输出 JSON/Table |
| `--mcp` initialize | `capabilities.tools/resources` 正常 |
| MCP `tools/list` | library/play/sessions，play 描述带 `[safety: T1 confirm]` |
| MCP `library` | 返回 9 个 XP3 的 JSON（T0 放行） |
| MCP `play` | 被安全门拒绝（T1 自动化面默认拒绝） |
| `--gui`（4301） | `HTTP 200`，页面含「游戏库」，`?cmd=library` 正常 |
| GUI `/llms.txt` | 列出命令、参数、安全级别、执行协议 |
| GUI `/.well-known/agent.json` | 列出 skills 与 safety |
| GUI `POST /run`（play） | 返回 session_id；SSE 进度 started/tick/view/done；`4300/api/health` = 200 |
| 播放器 | 仍是 yuzu-web；会话 URL `http://127.0.0.1:4300/` |

---

## 4. 关键实现

### 4.1 安全策略必须在注册前注入

`Registry::new()` 默认 `DenyElevated`，且安全门在 `register()` 时包住 handler。因此：

```rust
let backend = detect_registry_backend();
let policy: Arc<dyn SafetyPolicy> = match backend {
    Backend::Mcp => Arc::new(DenyElevated),
    _ => Arc::new(Interactive),
};
let mut registry = Registry::new().with_policy(policy);
// 再 register(...)
lilyco::run_registry_with("yuzu-lilyco", registry, backend);
```

如果先 `Registry::new()` 注册、再依赖 `run_registry` 重建策略，内层 DenyElevated 已经封住 T1，CLI/GUI 也会被拒。这是接入时踩到的 Lilyco 行为，建议上游在 `into_registry_with_policy` 里剥离旧门或文档标注。

### 4.2 `--web` 是 Lilyco 的后端标志

Lilyco 把 `--web` 当作“启动 Web GUI”的别名；因此 `play` 的前端目录参数命名为 **`--web-dir`**，避免把普通命令误判成 GUI。

### 4.3 端口

- GUI 默认 8080（Lilyco），常与其它服务冲突；`yuzu-lilyco --gui` 在未设置 `LILYCO_PORT` 时自动用 **4301**。
- 游戏资源服务用 **4300**（Lilyco 端口分配：4300 游戏段）。
- MCP/CLI 不自动起 GUI。

### 4.4 会话生命周期

- GUI / MCP 进程常驻时，`play` 启动的 `yuzu-server` 线程持续可用。
- CLI `play` 是一次性进程：命令返回后进程退出，线程随进程结束。商用应改为：
  - 子进程 + PID 管理，或
  - Tauri 壳内常驻（lilyco-tauri），或
  - 独立 `yuzu-serve` 守护进程。
- `sessions` 目前只列当前进程内会话；跨进程需要落盘/守护进程。

---

## 5. 当前缺口 / 后续

| 缺口 | 说明 | 下一步 |
|---|---|---|
| 播放器内嵌 | Lilyco GUI 固定路由，无 iframe/自定义页面扩展点；当前 `play` 返回 URL，用户在新标签打开 | 给 lilyco-gui 加 `custom_routes`/`serve_with`，或改用 lilyco-tauri 桌面壳嵌入 WebView |
| APK 解包 | MVP 只扫描数据目录（XP3）；APK 解包仍在 yuzu-cli 私有函数 | 把 `yuzu-cli` 的 prepare/serve 提成库函数，供 yuzu-lilyco 直接调用 |
| stop/守护 | `yuzu-server::serve` 无 shutdown 句柄 | 子进程 + 信号/超时回收，或给 yuzu-server 加 graceful shutdown |
| 游戏封面/卡片 | `Component` 有 Table/Avatar，但没有通用 Image 组件 | 给 lilyco-core 加 `Image`/`Custom`（additive-only），或前端自定义 |
| 商业化 | `lilyco-license` / `lilyco-pay` / `lilyco-permission` 已在框架中 | 后续接许可证/订阅/权限 |
| 桌面分发 | 当前是 `yuzu-lilyco` 二进制 + 浏览器 | Tauri 壳 + 单文件安装包 |

---

## 6. 结论

- **MCP 支持是强项**：自动 tools/list、JSON Schema、SSE progress、resources、图片内容块、安全分级；`library` 可直接给 AI 用，`play` 默认要求人工确认。
- **GUI 可用**：shadcn 控制台、游戏库 Table、SSE 进度、AI 发现端点（llms.txt/agent.json/openapi）。
- **不是 CLI 启动器**：GUI/MCP 是主入口；CLI 只是同一 Registry 的一个调用面。
- **播放器仍是独立前端**：这是刻意保留的边界；要内嵌再做 lilyco-gui 扩展或 Tauri。