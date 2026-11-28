# yuzu-engine 性能优化与前后对比（2026-11-29）

- **基线**：`main @ 75b3cbf`（优化前）
- **优化后**：当前工作区（未提交）
- **环境**：CachyOS Linux / 本机 / `cargo build` dev profile（非 release）
- **数据**：千恋万花 APK 提取的 9 个 XP3（`/tmp/yuzu-apk-local.yhJkHD/yuzu-data/千恋万花`）
- **方法**：同机、同数据、同端点顺序；每项 3–10 次取平均，首次请求单独记录
- **服务**：基线 18082（`/tmp/yuzu-server-baseline`）/ 优化后 18083（`target/debug/yuzu-server`）

> 相对对比有效；dev 构建的绝对耗时会高于 release。前端合成测量在 ego-browser（软件渲染）下完成，真实 Chrome 需复测。

---

## 1. 本次落地的优化

| # | 优化 | 代码位置 | 说明 |
|---|---|---|---|
| 1 | XP3 mmap + 文件名 HashMap 索引 | `crates/yuzu-xp3/src/lib.rs`（`ArchiveData`、`from_data`、`open_file`、`file`） | 服务端不再把 600MB+ 归档整包读入堆；`file()` 从线性扫描改为 O(1) |
| 2 | 解压/解码移出 async 线程 | `crates/yuzu-server/src/api.rs`（`spawn_blocking`） | `/files`、`/file`、`/scn`、`/img` 不再阻塞 tokio worker |
| 3 | 解码图像缓存 | `crates/yuzu-server/src/api.rs`（`ImageCache`、`archive_img`） | Moka 128MB 权重缓存；重复图像请求直接命中 |
| 4 | HTTP 压缩 | `crates/yuzu-server/src/api.rs`（`CompressionLayer`）、`Cargo.toml` | gzip/br/deflate；JSON/HTML/JS/WASM 体积下降 |
| 5 | 前端预取并发上限 | `web/main.js`（`prefetchSceneAssets`、`runLimited`） | 74 个资源不再无上限并发，最多 6 路 |
| 6 | 跳过模式不合成 + 停止补合成 | `web/main.js`（`showChara`、`lastChara`、`ctl-skip`） | 跳过时只记录最后立绘；停止跳过时补一次合成 |
| 7 | 可观测性 | `web/main.js`（合成/预取日志加 ms） | 日志可直接看到 `@3600×5100 721ms` / `@1800×2550 ...ms` / 预取耗时 |

---

## 2. 后端对比

| 指标 | 优化前 | 优化后 | 变化 |
|---|---:|---:|---:|
| `/api/archives` 平均 | 4.05 ms | 4.18 ms | 基本持平（噪声） |
| `/api/archives/data.xp3/files` **首次** | 170.56 ms | **15.73 ms** | **−90.8%** |
| `/api/archives/data.xp3/files` 二次平均 | 11.92 ms | 8.26 ms | −30.7% |
| `/img` 首次（打开 fgimage + 解码） | 1081.23 ms | **10.49 ms** | **−99.0%** |
| `/img` 10 次平均 | 111.81 ms | **1.51 ms** | **−98.6%** |
| `/img` 缓存命中（后续） | 3.6–4.8 ms | **0.46–0.69 ms** | **−85%+** |
| `/img` 20 并发（8 线程）平均 | 5.89 ms | **2.08 ms** | **−64.7%** |
| `/img` 20 并发 P95 | 9.31 ms | **2.96 ms** | **−68.2%** |
| `/scn` 单次平均（2.2MB SCN） | 443.57 ms | 415.31 ms | −6.4% |
| `/scn` 4 并发总耗时 | 740 ms | **642 ms** | −13.2% |
| `voice.xp3/files` **首次**（617MB 归档） | **17869.46 ms** | **419.50 ms** | **−97.7%** |
| 打开 voice 后 `VmRSS` | 662,344 kB | **144,244 kB** | **−78.2%** |
| 打开 voice 前后 RSS 增量 | +422,180 kB | **+3,056 kB** | **−99.3%** |

### 2.1 关键结论

- **最大收益是 XP3 mmap**：`voice.xp3` 首次从 17.9s 降到 419ms，常驻内存从 +422MB 降到 +3MB；`img` 首次打开 `fgimage1080.xp3` 也从 1081ms 降到 10.49ms。
- **解码缓存让重复图像请求接近免费**：`/img` 平均 111.81ms → 1.51ms，并发 P95 9.31ms → 2.96ms。
- **`/scn` 仍是 CPU 型端点**：反编译 2.2MB SCN 约 415ms，`spawn_blocking` 不改变总时长，但不再阻塞其它请求；并发 4 个从 740ms 降到 642ms（tokio 多线程 + blocking 线程池）。
- **`voice.xp3/files` 仍有 419ms**：主要是索引解析 + 3.96MB JSON 序列化；下一步可对 `/files` 做 JSON 缓存或压缩（压缩后 116KB 的 data 列表降到 25KB）。

### 2.2 HTTP 压缩对比（优化后启用）

| 端点 | 原始 | gzip | 变化 |
|---|---:|---:|---:|
| `/`（HTML+内联 CSS） | 7,376 B | 2,405 B | −67.4% |
| `/api/archives`（JSON） | 539 B | 193 B | −64.2% |
| `/api/archives/data.xp3/files`（JSON） | 116,073 B | 25,009 B | −78.5% |

`Cache-Control: no-cache` 保留（版本一致性）；`Content-Encoding: gzip` 已实测。

---

## 3. 前端对比

### 3.1 跳过模式（301 场景 *mur_part_01:2，1354 效果）

| 版本 | 结果 |
|---|---|
| 优化前（基线） | 跳过 26s 后 ego-browser 报 **renderer not responding**，页面无响应 |
| 优化后 | 跳过 **30s** 日志持续推进到 `mur301_068.ogg`，页面仍可查询；跳过期间**无 `[立绘合成]`**；`#character` 保持隐藏 |
| 停止跳过 | 自动补合成最后一次立绘：`ムラサメ 服装私服 表情30 → 3/3 层 @3600×5100 **721ms**`，`#character` 恢复 3600×5100 |

> 基线卡死是本次优化的直接动因；优化后跳过不再触发 canvas 合成，主线程压力大幅下降。

### 3.2 预取

| 场景 | 资源数 | 并发 | 耗时 |
|---|---:|---:|---:|
| 首次加载 001 章（12 场景） | 74 | 6 | **4,111 ms** |
| 跳转 301 章（4 场景） | 36 | 6 | **2,729 ms** |

> 优化前 `Promise.allSettled(74)` 无上限；现在按 6 路队列执行，避免一次性抢带宽/主线程。

### 3.3 WASM 编译/执行（未改动，基线记录）

| 指标 | 值 |
|---|---:|
| `compile_scn`（2.2MB SCN） | 67.2–112.2 ms |
| `kag_run_scene`（301 场景，1354 效果） | 56.8–92.3 ms |

> WASM 引擎本次未改；WASM 构建通过（`cargo build -p yuzu-wasm --target wasm32-unknown-unknown --release`），产物 711,071 B（未跑 wasm-opt）。

---

## 4. 验证

- `cargo test --workspace` → **EXIT=0，0 failed**
- `cargo clippy --workspace --all-targets` → 仅剩 2 个既有 warning（`yuzu-xp3` 循环变量、`yuzu-scn` example），新增 `type_complexity` 已消除
- `cargo build -p yuzu-wasm --target wasm32-unknown-unknown --release` → 成功
- `node --check web/main.js` → 通过
- 后端冒烟（优化前）11/11；优化后端点、压缩、缓存、mmap 均实测

---

## 5. 复现命令

```bash
# 基线
cp target/debug/yuzu-server /tmp/yuzu-server-baseline
/tmp/yuzu-server-baseline --data /tmp/yuzu-apk-local.yhJkHD/yuzu-data/千恋万花 \
  --web ./web --addr 127.0.0.1:18082

# 优化后
cargo build --workspace
./target/debug/yuzu-server --data /tmp/yuzu-apk-local.yhJkHD/yuzu-data/千恋万花 \
  --web ./web --addr 127.0.0.1:18083

# 端点计时
curl -w "%{time_total}\n" -o /dev/null http://127.0.0.1:18083/api/archives
curl -w "%{time_total}\n" -o /dev/null \
  "http://127.0.0.1:18083/api/archives/fgimage1080.xp3/img?path=$(python3 -c 'import urllib.parse;print(urllib.parse.quote("ムラサメa_1978.tlg"))')"

# 压缩
curl -s -D - -o /dev/null -H "Accept-Encoding: gzip" http://127.0.0.1:18083/api/archives | grep -i content-encoding
```

---

## 6. 已知限制 / 后续

1. **dev 构建**：以上为 debug 数据；release 会更快，发布前应复测。
2. **前端合成环境**：ego-browser 为软件渲染，单次 3600 合成 721ms；真实 Chrome（GPU）预计更快，需在本机 Chrome 复测。
3. **`/scn` 未缓存**：每次 415ms；如播放器热路径需要，可缓存反编译文本或改用 WASM 本地编译。
4. **跳过模式立绘不更新**：停止跳过时补一次合成；若选择点/截图需要实时立绘，可在到达选择点时补合成。
5. **mmap 生命周期**：归档更新需重启服务；Windows 下映射文件的删除/替换需注意。
6. **wasm-opt**：本次未加；`web/build.sh` 可增加 `wasm-opt -Oz`（Binaryen）。