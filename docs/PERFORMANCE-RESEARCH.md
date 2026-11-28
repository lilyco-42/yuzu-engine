# yuzu-engine 前后端性能调优调研

- **日期**：2026-11-29
- **基线**：`main @ 75b3cbf`（`docs: 添加丛雨立绘合成截图`）
- **范围**：只读调研 + 报告；**未修改业务代码、未新增依赖、未发布、未推送外部仓库**
- **方法**：代码审阅（前端播放器 / WASM / Rust 后端）→ 提取瓶颈 → GitHub 清单与项目检索 → `gh api` / `curl` 验证链接 → 给出优先级与 benchmark 计划

> 说明：本报告把 awesome 清单当作**线索**，结论落在具体项目、具体代码位置和可验证的 benchmark 上。

---

## 0. 结论摘要

1. **最值得先做的是后端三项低成本改造**：把 XP3 解压/图像解码移出 async worker（`spawn_blocking`）、给解码结果加并发缓存（`moka`）、给 HTTP 加压缩与 ETag/304（`tower-http`）。这三项不改前端协议，风险最低。
2. **前端最痛的是立绘合成**：`3600×5100` canvas + 多层 TLG→WebP→PNG，在跳过/自动模式连续切换表情时会把主线程打满；本轮实测已出现浏览器 renderer 不响应。优先考虑**按显示分辨率合成（1800×2550）+ Worker/OffscreenCanvas**。
3. **XP3 整包读入内存**是后端最大的结构性成本：`Xp3Archive` 直接持有 `Vec<u8>`，`voice.xp3` 617 MB、`bgm.xp3` 263 MB；一旦打开就永久留在 `Mutex<HashMap>` 里。建议用 `memmap2` + 归档 LRU，而不是继续扩大内存。
4. **WASM 体积不是当前主瓶颈**（`yuzu_wasm_bg.wasm` 约 510 KB），但 `web/build.sh` 没有跑 `wasm-opt`，属于低成本的确定性收益；WASM **全量编译 SCN** 才是切场景/首屏的主要计算成本。
5. **不建议现在做**：WebGPU/PixiJS 全面替换 Canvas2D、`rkyv` 索引改造。前者收益不确定、迁移面大；后者会改变 XP3 索引格式，风险高于收益。

---

## 1. 当前实现与性能热点

| # | 热点 | 代码位置 | 现状 / 证据 | 影响 |
|---|---|---|---|---|
| 1 | XP3 整包读入内存 | `crates/yuzu-xp3/src/lib.rs:115,146-148,191-225`；`crates/yuzu-server/src/repo.rs:35,79-83` | `open_file` 用 `fs::read` 读整个归档到 `Vec<u8>`，归档被 `Arc` 永久缓存在 `Mutex<HashMap>`，无逐出 | 打开 `voice.xp3`（617 MB）/`bgm.xp3`（263 MB）时内存与首次延迟高；9 归档全开可占 1 GB+ |
| 2 | 同步解压/解码跑在 async handler 里 | `crates/yuzu-server/src/api.rs:103-143`；`crates/yuzu-server/src/decode.rs:56-83`；`crates/yuzu-xp3/src/lib.rs:191-225` | `archive_file`/`archive_img`/`archive_scn` 直接调用同步 `repo.read` / `decode_image`，没有 `spawn_blocking` | TLG/PIMG 解码、zlib 解压、PNG 编码会阻塞 tokio worker；并发请求 P95 抖动 |
| 3 | 立绘合成画布 3600×5100 | `web/main.js:1311-1338`（尤其 `1323-1324`）、`:1304-1305` | 每次合成解码多层 TLG，按 3600×5100 画布叠加，再 `canvas.toBlob("image/png")`；按 `角色\|服装\|表情` 缓存 | 首次合成与连续表情切换很重；跳过/自动模式实测出现 renderer not responding |
| 4 | 大音频不进 64 MB LRU | `web/cache.mjs:7,124-138` | 内存 LRU 上限 64 MB；`set()` 对单文件 `bytes.length > maxBytes` 直接不缓存 | `voice.xp3` 617 MB / `bgm.xp3` 263 MB 的单条大资源无法进内存缓存；重复播放可能重复拉取 |
| 5 | WASM 全量编译 SCN | `web/main.js:615-618`；`crates/yuzu-wasm/src/lib.rs:50-64` | `compile_scn` 解析整个 SCN 后遍历所有 `scene_labels`、全部 `run` 成步骤流；切换到新剧本时全量重来 | 切文件/章节时 CPU 峰值；301 场景单次 `kag_run_scene` 1354 个效果、625 句台词 |
| 6 | 预取无并发上限 | `web/main.js:1342-1362` | 编译后对本文件全部 `cg_`/`bgm_` 资源 `Promise.allSettled`，一次性发起 74 个资源任务 | 与用户当前操作争带宽/主线程；首屏和转场互相抢资源 |
| 7 | 静态资源 `no-cache`、无 ETag/压缩 | `crates/yuzu-server/src/api.rs:37-46,151-157`；`crates/yuzu-server/Cargo.toml` | 全局 `Cache-Control: no-cache`；`tower-http` 只启 `fs` + `set-header`，无 `compression-*`；响应 `Body::from(bytes)` 一次性下发 | HTML/JS/JSON/WASM 每次重新校验、无 304、无 gzip/brotli；SCN 文本与 API JSON 传输体积偏大 |
| 8 | 资源索引全量加载 | `web/main.js:1095-1119`；`:192-205` | `ensureAssetIndex` 拉取 3 个归档的 3017 个资产；`archiveFilesOf` 把每个归档的完整文件列表缓存在内存 | 启动/首次立绘/模糊匹配时的固定成本；大归档列表占内存 |
| 9 | 响应无 Range/流式 | `crates/yuzu-server/src/api.rs:151-157` | `bytes_response` 用 `Body::from(Vec<u8>)`；无 `Content-Range`/`Accept-Ranges` | 大音频/大图像无法分段；浏览器 `<audio>` 拖动/续播不友好 |
| 10 | 归档缓存无上限、无失败回退 | `crates/yuzu-server/src/repo.rs:68-85` | `Mutex<HashMap>` 只增不减；`open` 的 `open_file` 在锁外执行，但并发重复打开仍可能发生（无 single-flight） | 长会话内存只增不减；并发首次打开同一归档有重复 IO |

> 附加观察：`Xp3Archive::file()` 是线性 `find`（`crates/yuzu-xp3/src/lib.rs:167-169`），`read` 每次按名字线性扫描；`data.xp3` 1141 条、`fgimage1080.xp3` 数千条，频繁读取时可考虑 `HashMap<name, index>`。

---

## 2. 前端候选资源（12）

> 适用性：**高** = 与当前瓶颈直接对应；**中** = 需要适配/验证；**低** = 暂不建议。
> 「结论」列标 **可直接落地** 的条目已具备明确接入点，不需要改变现有产品协议。

| # | 资源 | 类型 | 链接 | 适用性 | 一句话定位 | 结论 / 理由 |
|---|---|---|---|---|---|---|
| 1 | wasm-bindgen | 库 | https://github.com/wasm-bindgen/wasm-bindgen | 高 | Rust↔JS 绑定与 `--target web` 胶水代码生成 | **可直接落地**：已在用；升级并检查 `--target web` 产物，减少胶水体积与初始化成本 |
| 2 | Binaryen（wasm-opt） | 工具 | https://github.com/WebAssembly/binaryen | 高 | WASM 优化器/工具链，`wasm-opt -Oz` 压缩体积 | **可直接落地**：`web/build.sh:7-13` 目前只跑 `wasm-bindgen`，没有 `wasm-opt`；510 KB 的 `yuzu_wasm_bg.wasm` 有确定性压缩空间 |
| 3 | Comlink | 库 | https://github.com/GoogleChromeLabs/comlink | 高 | 让 Web Worker 像本地对象一样调用（RPC） | **可直接落地**：把立绘合成/TLG 解码/大数组处理移入 Worker，直接缓解 `web/main.js:1311-1338` 的主线程卡顿 |
| 4 | WebGAL | 案例 | https://github.com/OpenWebGAL/WebGAL | 高 | 网页端视觉小说引擎（场景/资源/存档/演出） | **可直接落地（参考）**：对标它的资源调度与场景切换策略；不直接引入依赖，先读实现与文档 |
| 5 | awesome-wasm | 清单 | https://github.com/mbasso/awesome-wasm | 中 | WebAssembly 生态精选清单 | **需验证**：作为工具/案例索引，不作为方案；从中筛选 wasm-opt、worker、benchmark 项目 |
| 6 | awesome-webgpu | 清单 | https://github.com/mikbry/awesome-webgpu | 中 | WebGPU 生态精选清单 | **需验证**：为“是否上 WebGPU”提供案例索引；当前 Canvas2D 已够用，先评估再决定 |
| 7 | awesome-wasm-zh | 清单 | https://github.com/wasmlang/awesome-wasm-zh | 中 | 中文 WebAssembly 资源精选 | **需验证**：中文资料索引，适合团队内部传播；同样不是结论 |
| 8 | wasm-bindgen-rayon | 库 | https://github.com/RReverser/wasm-bindgen-rayon | 中 | 在 Web 上用 Rayon 做 WASM 多线程 | **需验证**：可并行解码/合成，但要求 COOP/COEP + `SharedArrayBuffer`；部署头与本地服务需同步配置 |
| 9 | wgpu | 库 | https://github.com/gfx-rs/wgpu | 中 | 跨平台纯 Rust 图形 API（含 WebGPU 后端） | **需验证**：可作为未来渲染后端；当前舞台是 DOM/Canvas2D，迁移成本高，收益不确定 |
| 10 | WebGPU Samples | 案例 | https://github.com/webgpu/webgpu-samples | 中 | 官方 WebGPU 示例集 | **需验证**：只用于评估 WebGPU 能力与兼容性，不直接接入 |
| 11 | PixiJS | 库 | https://github.com/pixijs/pixijs | 中 | 高性能 2D WebGL/WebGPU 渲染引擎（批处理/纹理图集） | **需验证**：适合多图层舞台批渲染，但会引入新的 JS 运行时与资源管线，和现有 Canvas 合成需要边界设计 |
| 12 | Ren'Py | 案例 | https://github.com/renpy/renpy | 中 | 成熟视觉小说引擎（含 Web 构建） | **需验证**：参考其 Web 资源加载/存档/演出抽象；技术栈不同，不能直接复用 |

---

## 3. 后端候选资源（12）

| # | 资源 | 类型 | 链接 | 适用性 | 一句话定位 | 结论 / 理由 |
|---|---|---|---|---|---|---|
| 1 | Tokio | 运行时 | https://github.com/tokio-rs/tokio | 高 | Rust 异步运行时（`spawn_blocking` 等） | **可直接落地**：把 `repo.read`/`decode_image`/PNG 编码放进 `spawn_blocking`，消除 async worker 阻塞（对应热点 2） |
| 2 | tower-http | 库 | https://github.com/tower-rs/tower-http | 高 | Axum/Tower 的 HTTP 中间件（compression、fs、set-header） | **可直接落地**：启用 `CompressionLayer`；用内容哈希做 ETag/304；保留现有版本失效逻辑（对应热点 7） |
| 3 | Moka | 缓存 | https://github.com/moka-rs/moka | 高 | 高并发 Rust 缓存（同步/异步、带权重逐出） | **可直接落地**：缓存解码后的图像/解压后的条目（按归档+路径+版本），避免重复解码（对应热点 2、10） |
| 4 | Rayon | 并行 | https://github.com/rayon-rs/rayon | 高 | 数据并行库 | **可直接落地**：批量 TLG 解码/PNG 编码、预取多图时做有界并行；配合 `spawn_blocking` 使用 |
| 5 | memmap2 | 库 | https://github.com/RazrFalcon/memmap2-rs | 高 | 跨平台 mmap | **可直接落地**：XP3 用 mmap 只映射索引与按需段，替代整包 `Vec<u8>`（对应热点 1） |
| 6 | Axum | 库 | https://github.com/tokio-rs/axum | 高 | Rust HTTP 路由/请求处理 | **可直接落地**：已在用；配合中间件、`spawn_blocking` 与统一错误/超时 |
| 7 | DashMap | 库 | https://github.com/xacrimon/dashmap | 中 | 并发 HashMap | **需验证**：可替换 `Mutex<HashMap>` 的读争用，但 `open_file` 慢与内存上限问题仍需 mmap/LRU 解决 |
| 8 | lru-rs | 库 | https://github.com/jeromefroe/lru-rs | 中 | LRU 缓存实现 | **需验证**：给归档缓存加容量上限；但 Moka 的异步/权重能力更适合混合负载 |
| 9 | image-rs | 库 | https://github.com/image-rs/image | 中 | Rust 图像编解码 | **需验证**：PNG 编码可替换/加速；TLG 仍需现有自研解码，需单独基准 |
| 10 | zune-image | 库 | https://github.com/etemesi254/zune-image | 中 | 快速、内存友好的图像库 | **需验证**：适合 JPEG/PNG 编解码基准；TLG/PSB 不适用，不能直接替换全部路径 |
| 11 | BLAKE3 | 库 | https://github.com/BLAKE3-team/BLAKE3 | 中 | 高速内容哈希 | **需验证**：为 API/静态资源生成 ETag、为缓存键加内容指纹；比 mtime+size 更可靠 |
| 12 | rkyv | 库 | https://github.com/rkyv/rkyv | 低 | 零拷贝反序列化 | **暂不适用**：可优化索引读取，但会改变 XP3 解析/缓存格式，风险与迁移面大于当前收益 |
| 13 | awesome-rust | 清单 | https://github.com/rust-unofficial/awesome-rust | 中 | Rust 生态精选清单 | **需验证**：用于补充缓存/并发/图像库候选；不是方案本身 |
| 14 | krkr-xp3 | 参考 | https://github.com/awaken1ng/krkr-xp3 | 低 | KiriKiri XP3 解包/重打包工具 | **暂不适用**：已归档（最后更新 2018），仅作格式对照 |
| 15 | xp3-parser | 参考 | https://github.com/Myriad-Dreamin/xp3-parser | 低 | 小型 XP3 解码器 | **暂不适用**：规模小，作为索引格式的旁证 |

> 后端“可直接落地”共 6 项：Tokio、tower-http、Moka、Rayon、memmap2、Axum。

---

## 4. 前 5 项优化路线（按收益/成本排序）

### 4.1 后端：阻塞 IO 出 async + 解码结果缓存（成本低 / 收益高）

- **做法**：`archive_file`/`archive_img`/`archive_scn` 内的 `repo.read` 与 `decode_image` 包进 `tokio::task::spawn_blocking`；解码结果按 `(归档, 路径, 版本)` 存入 Moka（带权重上限，如 256 MB）。
- **预期收益**：tokio worker 不再被 zlib/TLG/PNG 阻塞；并发下 P95 明显下降；重复请求（立绘/背景）直接命中缓存。
- **验证**：50 并发请求 `/img` 与 `/scn` 的 P50/P95/P99；同一图像连续 10 次请求的解码次数/耗时。
- **风险**：blocking 线程池饱和（限制并发数）；缓存内存需上限；版本变更要参与缓存键。
- **资源**：Tokio、Moka。

### 4.2 后端：XP3 mmap + 归档 LRU（成本中 / 收益高）

- **做法**：用 `memmap2` 映射 XP3，索引只解析一次并按名字建 `HashMap`；读段时从 mmap slice 解压，不再 `fs::read` 整包；归档缓存改为按总字节/LRU 上限。
- **预期收益**：`voice.xp3` 617 MB 不再整包进堆；首开延迟下降；长会话内存可控。
- **验证**：打开 `voice.xp3` 前后 `VmRSS`；`/api/archives/voice.xp3/files` 首/二次耗时；连续打开 9 个归档的峰值内存。
- **风险**：Windows 文件锁/映射生命周期；归档更新时 mmap 失效；`unsafe` 边界需封装。
- **资源**：memmap2、lru-rs/Moka。

### 4.3 后端/传输：压缩 + ETag/304 + Range（成本低-中 / 收益中高）

- **做法**：`tower-http` 启用 `CompressionLayer`（gzip/br）；对静态资源与 API 生成 ETag（BLAKE3 或 size+mtime），支持 `If-None-Match` 返回 304；大音频/图像返回 `Accept-Ranges` + `Content-Range`。
- **预期收益**：HTML/JS/JSON/SCN 文本传输体积下降；浏览器缓存命中；音频拖动/续播可用。
- **验证**：`curl -H "Accept-Encoding: gzip" -I` 看 `Content-Encoding`；二次请求看 304；`curl -r 0-1023` 看 206。
- **风险**：现有 `no-cache` 是为了版本一致，改成 ETag 后必须保留“版本变更 → 失效”的语义；压缩对已压缩的 WebP/M4A 不应重复压。
- **资源**：tower-http、BLAKE3。

### 4.4 前端：立绘合成减负（成本中 / 收益高）

- **做法（分两步）**：
  1. **低风险**：合成画布从 3600×5100 降到 1800×2550（或按舞台显示高度 ×2 自适应），坐标与图层尺寸同比缩放；实测画质在 1080p 舞台仍足够。
  2. **中风险**：把 `compositeStand` 与 TLG 解码移到 Worker（Comlink 或手写 `postMessage`），主线程只接收 PNG/ImageBitmap；使用 `OffscreenCanvas` 时优先 `transferToImageBitmap`。
- **预期收益**：跳过/自动模式连续表情切换不再卡死；普通播放首次合成耗时下降约 4 倍（像素数）。
- **验证**：同一 `角色|服装|表情` 首次合成 ms、缓存命中 ms；跳过模式 30 秒内 `longtask` 数量/最长任务；页面 renderer 是否仍无响应。
- **风险**：画质/缩放比例需目检；Worker 与 IndexedDB 缓存的协作要避免重复拷贝；`OffscreenCanvas` 兼容性。
- **资源**：Comlink、wasm-bindgen-rayon（可选）。

### 4.5 前端：WASM 编译与首屏（成本中 / 收益中）

- **做法**：
  1. `web/build.sh` 加 `wasm-opt -Oz`（Binaryen），并确认使用 `profile.wasm-release`（`opt-level = "s"`）。
  2. `compile_scn` 从“全场景编译”改为“当前场景 + 跳转目标按需编译”；`kag_run_scene` 保持按场景执行。
  3. 首屏资源索引/预取加并发上限与优先级（当前 `prefetchSceneAssets` 无上限）。
- **预期收益**：wasm 下载/实例化更快；切章节 CPU 峰值下降；预取不抢当前操作带宽。
- **验证**：`yuzu_wasm_bg.wasm` 字节数；标题屏可交互时间、切章节到首句台词的 ms；`performance.getEntriesByName("yuzu_wasm_bg.wasm")` 的加载/编译耗时。
- **风险**：按需编译需要维护场景依赖图；`wasm-opt` 可能改变调试栈；预取策略要避免漏资源。
- **资源**：Binaryen、wasm-bindgen。

### 备选（成本低 / 收益中）

- 前端大音频分块缓存：`voice.xp3` 单条大文件不进 64 MB LRU，可按 Range/分块缓存最近 N 条；或把 LRU 上限改为自适应（按设备内存）。
- 后端 `file_names()` 线性扫描 → `HashMap` 索引；对 3017 资产的模糊匹配与读取更稳定。

---

## 5. Benchmark 计划

> 本报告只给计划，**尚未执行基准测试**。所有指标以当前 `75b3cbf` 为基线，改动后同环境复测。

### 5.1 前端

| 场景 | 方法 | 指标 | 通过标准（建议） |
|---|---|---|---|
| 立绘合成 | 浏览器 DevTools/Playwright：在 `compositeStand` 前后打 `performance.mark`（临时埋点，不提交）；或统计日志 `[立绘合成]` 的时间差 | 首次 3600×5100 3 层合成 ms；1800×2550 对比；缓存命中 ms | 首次 < 300 ms（目标），缓存命中 < 20 ms |
| 跳过/自动模式 | 进入 301 场景，开启跳过 30 s；`PerformanceObserver` 收集 `longtask` | 长任务数量、最长任务 ms、renderer 是否无响应 | 无 > 500 ms 长任务；页面保持可交互 |
| 场景切换 | Node：`web/pkg-node` 调 `compile_scn` + `kag_run_scene`；浏览器：点击章节到 `#dialogue-text` 非空 | 编译 ms、执行 ms、JSON 字节数 | 切章节 < 1 s（目标） |
| 首屏 | Lighthouse：`npx lighthouse http://127.0.0.1:18080/ --only-categories=performance`；`performance` 取 LCP/TBT | LCP、TBT、标题屏可交互时间、WASM 下载/编译耗时 | TBT < 200 ms；标题屏 < 2 s（目标） |
| 资源索引 | `performance.now()` 包住 `ensureAssetIndex`（3017 资产） | 首次/二次 ms | 首次 < 800 ms；二次命中 < 50 ms |

### 5.2 后端

| 场景 | 命令 / 方法 | 指标 |
|---|---|---|
| 归档列表 | `curl -w "@curl-format.txt" -o /dev/null -s http://127.0.0.1:18080/api/archives` | 首次/二次耗时、响应字节 |
| 文件清单 | 同上，`/api/archives/data.xp3/files`（1141 条） | 首次/二次耗时、JSON 字节 |
| 图像解码 | 连续 10 次 `/api/archives/fgimage1080.xp3/img?path=<TLG>` | 平均/P95 ms、解码次数（改动后应命中缓存） |
| 剧本反编译 | `/api/archives/data.xp3/scn?path=<2.2MB SCN>` | 耗时、响应字节 |
| 并发 | `seq 1 50 \| xargs -P 10 -I{} curl -s -o /dev/null ...`（或 `oha`/`hey`） | P50/P95/P99、RPS、错误率 |
| 内存 | `grep VmRSS /proc/$(pgrep -f yuzu-server)/status`，打开 `voice.xp3` 前后 | 峰值 RSS；目标是不随归档总大小线性增长 |
| 传输 | `curl -H "Accept-Encoding: gzip" -I ...`；`curl -r 0-1023 -I ...` | `Content-Encoding`、304、206 是否生效 |

### 5.3 注意事项

- 前端基准必须在**同一浏览器/同一设备**上对比，避免 GPU/缩放差异。
- 后端基准要固定 `RUST_LOG`、关闭调试构建（`--release`），并记录 CPU/内存。
- 立绘合成对比必须用同一 `角色|服装|表情`，并分别测“首次”和“缓存命中”。
- 任何优化落地后，至少复跑 `cargo test --workspace --locked` 与 `web/backend-smoke.mjs`。

---

## 6. 链接验证记录

验证时间：2026-11-29；方法：`gh api repos/<owner>/<repo>` 返回仓库元数据 + `curl -sL -o /dev/null -w "%{http_code}"` 检查。

| 状态 | 数量 | 说明 |
|---|---|---|
| 200 | 27 / 27 | 全部候选链接可访问 |
| 301/302 | 0 | 无重定向失败 |
| 404 | 0 | 无缺失仓库 |

已验证（全部 200）：

- https://github.com/mbasso/awesome-wasm
- https://github.com/mikbry/awesome-webgpu
- https://github.com/wasmlang/awesome-wasm-zh
- https://github.com/wasm-bindgen/wasm-bindgen
- https://github.com/WebAssembly/binaryen
- https://github.com/RReverser/wasm-bindgen-rayon
- https://github.com/gfx-rs/wgpu
- https://github.com/webgpu/webgpu-samples
- https://github.com/pixijs/pixijs
- https://github.com/OpenWebGAL/WebGAL
- https://github.com/renpy/renpy
- https://github.com/GoogleChromeLabs/comlink
- https://github.com/tokio-rs/axum
- https://github.com/tokio-rs/tokio
- https://github.com/tower-rs/tower-http
- https://github.com/moka-rs/moka
- https://github.com/xacrimon/dashmap
- https://github.com/rayon-rs/rayon
- https://github.com/image-rs/image
- https://github.com/etemesi254/zune-image
- https://github.com/RazrFalcon/memmap2-rs
- https://github.com/jeromefroe/lru-rs
- https://github.com/BLAKE3-team/BLAKE3
- https://github.com/rkyv/rkyv
- https://github.com/rust-unofficial/awesome-rust
- https://github.com/awaken1ng/krkr-xp3
- https://github.com/Myriad-Dreamin/xp3-parser

> 说明：`awaken1ng/krkr-xp3` 已归档（最后 push 2018-05-12），仅作格式参考；`Myriad-Dreamin/xp3-parser` 规模较小。两者均不推荐直接作为运行时依赖。

---

## 7. 建议的下一步（不在本 goal 范围内）

1. 先做 4.1 + 4.3（后端 `spawn_blocking`/缓存 + compression/ETag），用 5.2 的基准确认收益。
2. 再做 4.2（XP3 mmap），重点监控 `voice.xp3` 的内存与首开时间。
3. 前端先做 4.4 的“降分辨率”低风险步骤，确认画质可接受后再上 Worker。
4. 4.5 的 `wasm-opt` 可作为独立小改动先合入；按场景编译需要单独设计 API。
5. WebGPU/PixiJS/rkyv：先做 spike，不进入主线；等 4.1-4.4 的基准稳定后再评估。

---

## 8. 参考与边界

- awesome 清单只用于发现候选；本报告的结论基于 yuzu-engine 的代码路径与可验证指标。
- 本报告没有执行 benchmark，也没有修改业务代码；所有「预期收益」均为基于实现结构的估计，需用第 5 节计划验证。
- 基线 commit：`75b3cbf`（`main`）；如代码继续演进，引用行号需重新核对。