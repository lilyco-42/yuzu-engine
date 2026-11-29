# CG / 音乐 / 影片鉴赏与手机使用

- **日期**：2026-11-29
- **代码**：`web/`（CG/音乐/影片 UI）、`crates/yuzu-pimg`（CG 差分）、`crates/yuzu-server`（CG 索引 / 影片 / 音乐）

## 1. 原版 Extra 的四个模式

| 模式 | 内容 | yuzu 实现 |
|---|---|---|
| **CG 鉴赏** | 事件 CG + 差分；原版 CG 模式本身不带台词 | 123 组（EV 93 + SD 29 + 结局 1），24 组/页；差分左右切换 |
| **音乐鉴赏** | `soundlist.csv` 曲目 | 53 首，播放 `bgm.xp3` 的 Ogg Opus |
| **影片鉴赏** | OP + ED | 7 个 MP4（`video/*.mp4`），HTML5 视频 |
| **场景回想** | 台词 + 语音 + BGM | 画廊里的「场景回想」按 CG 组扫描 SCN，找到引用该 CG 的场景并直接 `loadSceneFile + playScene`；无引用时回退场景图 |

> CG 鉴赏里新增 **BGM 开关**（默认 `BGM01`），对应原版 `SoundInGallery`；台词/语音属于场景回想，不塞进 CG 图。
>
> 场景回想接口：`GET /api/cg/scene?group=ev101` → `{file,label}`；首次扫描 SCN 后缓存，`ev101` 约 0.49s，靠后的 `ev111` 约 4.9s；命中缓存后毫秒级。

## 2. 数据要求

```text
<data>/
  data.xp3                 # cglist.csv / soundlist.csv / thum
  data1080.xp3             # SD CG（SD001AA.PNG 等）
  evimage1080.xp3          # 事件 CG（ev101a.pimg 等）
  bgm.xp3                  # BGM（*.opus）
  video/                   # OP/ED MP4
    OP_720.mp4
    ED1_Yosh720.mp4 ...
```

APK 中的影片是 WMV，浏览器不能直接播放；用 ffmpeg 转 H.264/AAC：

```bash
mkdir -p video
unzip -p 千恋万花.apk assets/file/video/OP_720.wmv > video/OP_720.wmv
ffmpeg -y -i video/OP_720.wmv -c:v libx264 -preset veryfast -crf 23 -c:a aac -b:a 160k video/OP_720.mp4
# 其余 ED1..ED6 同理
```

## 3. 性能（release）

| 项 | 结果 |
|---|---|
| `/api/cg` 首次（扫描 112 个 PIMG） | ~3.3 s（之后写入 `.yuzu-cg-index.json`） |
| `/api/cg` 缓存/重启后 | 6–19 ms |
| CG 差分首次 | ~70–130 ms |
| CG 差分缓存/预加载 | ~1–2 ms |
| 画廊打开（索引已缓存） | ~7 ms |
| 缩略图/页 | 24 张，不再一次拉 94+ 张 |
| 影片准备 | ~200 ms |

优化点：
- release 构建（不是 debug）；
- CG 索引落盘 + 主界面加载完后预构建；
- 每次只解码当前差分需要的 2 层（旧实现每次解码 18/64 层）；
- 前端预加载下一张差分；
- 24 组/页分页；
- 场景预取延迟到 idle，避免首屏抢资源。

## 4. 手机端怎么用

### 4.1 同一 Wi-Fi（当前最简方式）

电脑端（当前 4302 只绑 127.0.0.1，手机访问不到，需要改 0.0.0.0）：

```bash
# 在仓库根目录；data 指向已解包的千恋万花目录
./target/release/yuzu-server \
  --data /path/to/千恋万花 \
  --web ./web \
  --addr 0.0.0.0:4302
```

手机浏览器打开：

- 电脑有线：`http://192.168.10.218:4302/`
- 电脑 Wi-Fi：`http://192.168.10.15:4302/`

> 只在信任的局域网开；当前没有账号/鉴权，不要把 4302 映射到公网。

手机可用的功能：标题屏、剧情、CG（含 SD/差分）、音乐、影片、存档；渲染和数据仍在电脑，手机只负责显示。

### 4.2 手机完全离线

当前 `yuzu-server` 是桌面 Rust 进程，**还不是 Android 安装包**。纯离线需要：

1. **Tauri 2 Android**（推荐）：WebView + 内嵌 Rust sidecar，把 `yuzu-server` 和 `web/` 打进 APK；
2. **Termux**：在手机跑 aarch64 `yuzu-server` + 浏览器，手动但可行；
3. PWA 不可行：浏览器无法稳定读取手机上的大 XP3/APK。

## 5. 已知限制

- iOS Safari 对 Ogg Opus 的支持不稳定；若主要面向 iPhone，需要把 BGM 转 AAC/M4A 或提供转码端点。
- 场景回想从**场景开头**播放（不是精确到 CG 那一句）；同一 CG 被多个场景引用时取第一个。
- 场景映射是“按需扫描”：首次点靠后的 CG（如 ev111）要扫约 95 个 SCN，约数秒；命中后内存缓存。
- 影片来自 APK `assets/file/video`，不是 XP3；`yuzu-cli` 目前只提取 XP3，影片提取/转码仍需脚本或后续集成。