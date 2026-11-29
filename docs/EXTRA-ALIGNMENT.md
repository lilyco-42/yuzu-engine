# Extra / 鉴赏 —— 原版 APK 对齐表

- **日期**：2026-11-29
- **唯一依据**：千恋万花 APK 内 `data.xp3` 脚本（不是实机猜测、不是自创流程）
- **范围**：仅 Extra/鉴赏（CG、音乐、影片、场景回想）；不改剧情引擎、存档、设置
- **验证方式**：CDP 驱动 `http://127.0.0.1:4302/` 真实点击 + 脚本逐项对照

## 1. 原版脚本清单（First action 结果）

从 `data.xp3` 解码（`yuzu-cli xp3 read` + `yuzu-cli scenario`）得到：

| 脚本 | 用途 | 关键字段 |
|---|---|---|
| `sysscn/cgmode.ks` | CG 模式入口 | `*view` / `*viewloop` / `*view_next`；`cgmode→scenemode/soundmode`（:92/:95） |
| `sysscn/cgmode.tjs` | CG 模式 UI（TJS2 编译，非文本编码） | `CgGalleryMode` 系列 |
| `sysscn/cgview.tjs` | CG 查看层 | `UiBasedCgViewLayer` |
| `sysscn/soundmode.ks` | 音乐模式入口 | `*page` / `*back`；`soundmode→cgmode/scenemode`（:47/:50） |
| `sysscn/soundmode.tjs` | 音乐模式 UI | `SoundGalleryMode` |
| `sysscn/scenemode.ks` | 场景回想入口 | `*view_start` → `recollection`；`scenemode→cgmode/soundmode`（:73/:76） |
| `sysscn/scenemode.tjs` | 场景回想 UI | `SceneGalleryMode` |
| `main/extra.ks` | Extra 主入口 | `*view_cg`（66）、`*view_scene`（66 前）、`cgview`（78） |
| `main/yuzu_extra.tjs` | 自定义模式类 | `SoundInGallery`（:1063）、`CustomCgMode`（:1832）、`CustomSceneMode`（:1945）、CG 键位（:1716-1736） |
| `main/cglist.csv` | CG 索引 | 123 组 `thum_*` |
| `main/soundlist.csv` | 音乐索引 | 53 首曲目 |
| `main/scenelist.csv` | 场景回想索引 | 31 行（24 个 `replay*...` 有效项 + 影片占位） |
| `scenario/replay.ks` | 场景回想跳转表 | `replay*<场景>` → `シーン回想開始 storage="..." target=*...` |

**数据字段清单**：
- CG 组数：**123**（EV 93 + SD 29 + NE 1，均由 cglist.csv 的 `thum_` 行驱动）
- 音乐曲目数：**53**（soundlist.csv，`#ファイル名,タイトル`）
- 影片数：**7**（APK `assets/file/video/` 的 OP + ED1..ED6）
- 场景回想列表来源：`main/scenelist.csv` + `scenario/replay.ks`（**不是** CG 映射）

## 2. 模式/入口逐项对齐

| 原版行为（脚本依据） | 当前实现 | 偏差 |
|---|---|---|
| Extra 含 CG / 音乐 / 场景回想三个独立模式，互相 `sysjump`（cgmode.ks:92/95 等） | 标题屏与鉴赏面板各有 4 个独立入口按钮（CG/影片/音乐/场景回想），页签可互切 | 无 |
| CG 鉴赏只有图片/差分/BGM（`SoundInGallery` yuzu_extra.tjs:1063；CG 模式类 :1832） | CG 查看器仅图片 + 差分翻页 + BGM 开关；**已删除**自创的「场景回想」按钮 | 无 |
| CG 差分左右键切换（yuzu_extra.tjs:1726-1727 `VK_LEFT/RIGHT → moveSimpleDiff`） | 「上一张/下一张」按钮 + 点击图像 + 预加载下一差分 | 无（键盘左右键未绑，属 UI 差异） |
| CG 空格进入下一 CG（yuzu_extra.tjs:1732 `VK_SPACE → quit(true)`） | 点击图像推进 | 无（未绑空格） |
| 音乐列表来自 `soundlist.csv`（yuzu_extra.tjs:690 `.csv = "soundlist.csv"`） | 53 首按 CSV 顺序显示，播放/暂停/上一首/下一首 | 无 |
| 音乐播放模式 one/all/shuffle（yuzu_extra.tjs:673/871 `extraBgmPlayMode`） | 顺序播放 + 播完自动下一首 | **简化**：无 one/shuffle 切换 |
| 场景回想来自 `scenelist.csv` → `replay.ks`（scenemode.ks:57 `*view_start` → `Current.action("view")`） | 独立「场景回想」模式，24 项，选中后 `loadSceneFile` + `playScene` 从场景开头播放 | 无 |
| 场景回想恢复 BGM（custom.ks:325 `tf.sceneModeLastBGM`） | 进入场景回想时暂停 BGM，播放场景自带 BGM | 部分 |
| OP/ED 影片（scenelist.csv `replay*opmovie` / `edmovie_*`） | 「影片鉴赏」7 个 MP4（APK video 目录转换） | 无 |

**关键设计决策**：CG 鉴赏与场景回想**完全解耦**。原版 CG 模式不跳对话场景，这是之前自创的行为，已彻底移除（前端 `gallerySceneRecall` / `#gallery-scene` 按钮，以及后端自创的 `/api/cg/scene` 端点、`find_cg_scene` / `cg_group_from_resource` / `cg_scene_cache` 均已删除；该端点现返回 404）。场景回想独立成模式，数据源为原版 `scenelist.csv` + `replay.ks`。

## 3. 实现与 bug 修复记录

场景回想落地过程中发现并修复三个真实 bug（均有脚本依据）：

1. **patch 层 `replay.ks` 是 UTF-16LE**（BOM `ff fe`），不是 KiriKiri `fe fe` 压缩编码 → `decodeKiriText` 增加 UTF-16LE 分支。
2. **`readEntry` 模糊匹配误取错文件**：`scenelist.csv` 在 overlay 层被模糊匹配成 patch 层的 `scenelist.scn`（PSB，94755B）→ 改为精确路径 `apiBytes('/api/archives/data.xp3/file?path=...')`。
3. **`replayMap` 标签行解析错误**：原实现在同一行同时匹配标签与 `シーン回想開始`，但二者在不同行 → 改为记住最近 `*label` 行，解析出 24 项。

另外：`IMAGE_ARCHIVES` 加入 `evimage1080.xp3`，剧情内 CG 背景（如 `ev101aa`）现按 CG 变体索引渲染，解决「场景回想背景不是 CG」问题。

## 4. 验证证据

所有截图位于 `docs/evidence/`（1280×757，非黑像素 99–100%）：

| 文件 | 内容 | CDP DOM 断言 |
|---|---|---|
| `01-title.png` | 标题屏（含 4 个鉴赏入口） | 按钮：开始游戏/场景图/Extra/CG/影片/音乐/场景回想 |
| `02-cg-grid.png` | CG 网格 | 24 项，`1/6 · 123` |
| `03-cg-viewer.png` | CG 查看器 | `naturalWidth=1920`，`ev101 · 1/18 · ev101aa`，BGM 开关可见 |
| `04-music-grid.png` | 音乐列表 | 53 项 |
| `05-music-play.png` | 音乐播放 | `SongOP.opus`，`恋ひ恋う縁 (ShortVer.) · 1/53` |
| `06-movie-grid.png` | 影片列表 | 7 项 |
| `07-movie-play.png` | 影片播放 | `readyState=4`，`ED1_Yosh720.mp4` |
| `08-scene-recall.png` | 场景回想列表 | 24 项，`EV111 → chapterH1yos` 等 |
| `09-scene-play.png` | 场景回想播放 | speaker=芳乃🔊，台词「啊、嗯嗯……」 |

**日志证据**：
```text
[场景回想] EV111 → 110・芳乃－初体験ver1.01 chapterH1yos
▶ 引擎执行 *chapterH1yos
[章节] 1-3
```

**命令验证**：
- `cargo test --workspace` → **57 passed / 0 failed**（exit 0）
- `node --check web/main.js` → exit 0
- `/api/cg` → 200（10ms）；`/api/media` → 200
- CDP 全程 `Runtime.exceptionThrown` = 0

## 5. 已知偏差（如实记录，未伪装完成）

1. **键盘快捷键未绑定**：原版 CG 模式有左右键切差分、空格下一 CG（yuzu_extra.tjs:1726/1732）；当前用按钮/点击代替。
2. **音乐播放模式简化**：原版有 one/all/shuffle（`extraBgmPlayMode`），当前只有顺序播放。
3. **场景回想 BGM 恢复**：原版 `custom.ks:325` 记住 `tf.sceneModeLastBGM`；当前仅暂停 BGM 并播放场景自带 BGM。
4. **影片来源**：原版 OP/ED 在 APK `assets/file/video/`（WMV）；当前播放的是转码后的 MP4，不是原文件直读。

以上偏差不影响「四个模式独立、数据与脚本一致、可播放」的主目标，但若要 100% 像素级一致仍需补快捷键与播放模式切换。
