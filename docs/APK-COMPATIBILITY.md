# 其他 APK 与 yuzu-engine 的兼容性评估（2026-11-29）

- **检查范围**：`/home/lilyco/下载/AyuGram Desktop/` 下的 APK
- **方法**：`unzip -l` 查看 `assets/`、`lib/`、脚本/归档扩展名；结合已跑通的千恋万花基准
- **结论先行**：只有千恋万花（KiriKiri/YuzuSoft）可直接兼容；另外两个分别是 **ONScripter** 和 **Ren'Py**，当前引擎不能直接运行。

---

## 1. 一览

| APK | 大小 | 引擎 / 运行时 | 关键文件 | 兼容性 |
|---|---:|---|---|---|
| 千恋万花.apk | 1.7 GB | KiriKiri / YuzuSoft（XP3 + SCN PSB） | `data.xp3`、`fgimage1080.xp3`、`voice.xp3` | **兼容**（已实测 9 归档 / 14 项） |
| 【冷狐】素晴日.apk | 1.1 GB | ONScripter（NScripter 派生） | `assets/nscript.dat`、`assets/arc*.nsa`、`libapp_onscripter*.so` | **不兼容**（脚本/归档格式不同） |
| 【安卓直装】君与彼女与彼女之恋_v1.56.apk | 1.7 GB | Ren'Py | `lib/arm64-v8a/librenpython.so`、`assets/x-game/x-script/*.rpyc`、`x-options.rpyc` | **不兼容**（需要 Ren'Py 运行时） |

---

## 2. 证据

### 2.1 素晴日 — ONScripter

`unzip -l` 关键输出：

```text
assets/nscript.dat                    3,852,044 B
assets/arc.nsa                      394,897,802 B
assets/arc1.nsa                     715,712,105 B
assets/arc2.nsa                      15,287,639 B
assets/system.lua                        2,570 B
lib/armeabi-v7a/libapp_onscripter-16bpp.so
lib/armeabi-v7a/libapp_onscripter-32bpp.so
lib/armeabi-v7a/libapp_onscripter-jp.so
lib/armeabi-v7a/libsdl-1.2_jni.so
```

- `nscript.dat` 是 NScripter/ONScripter 的编译脚本；`arc*.nsa` 是 NScripter 归档。
- 运行库是 `libapp_onscripter-*.so`，不是 KiriKiri 的 `libkrkr2.so`。
- yuzu-engine 的 `yuzu-scn`（PSB SCN）与 `yuzu-xp3` 均无法解析这些格式。

### 2.2 君与彼女与彼女之恋 — Ren'Py

`unzip -l` 关键输出：

```text
lib/arm64-v8a/librenpython.so
assets/x-game/x-options.rpyc
assets/x-game/x-script/x-a/x-a0001.rpyc
assets/x-game/x-script/x-a/x-a0111.rpyc
assets/x-game/x-bgm/x-ttb01.ogg
assets/x-game/x-OP.mkv
```

- `librenpython.so` + 大量 `*.rpyc`（Ren'Py 编译脚本）+ `x-options.rpyc` 是 Ren'Py 项目的典型结构。
- Ren'Py 使用 `.rpa` 归档与 `.rpyc` 字节码，不是 XP3 + PSB SCN；yuzu-engine 无 Ren'Py 解释器。

### 2.3 千恋万花 — KiriKiri/YuzuSoft

已通过 `yuzu-cli` 实测：

- 9 个 XP3 归档；
- `backend-smoke.mjs` 11/11；
- 标题屏 → 开始游戏 → 剧情 → 景图 → 存档 14 项；
- 立绘合成、语音、BGM、场景跳转均可用。

---

## 3. 为什么不建议“直接兼容”

| 维度 | yuzu-engine | ONScripter | Ren'Py |
|---|---|---|---|
| 脚本 | PSB SCN（KiriKiri） | `nscript.dat` | `.rpyc` 字节码 |
| 归档 | XP3 | `.nsa` | `.rpa` |
| 运行时 | Rust/WASM + 自研 KAG 子集 | C/SDL 的 ONScripter | Python + Ren'Py 运行时 |
| 渲染 | Canvas2D + 立绘合成 | SDL 1.2 | Ren'Py 自己的渲染/转场 |

强行在 yuzu-engine 内兼容两种完全不同的脚本/归档/运行时，会导致：

- 引入两套解释器与资源层，破坏当前“单一 WASM 运行时”的简洁性；
- 无法复用现有 XP3/SCN/立绘合成/存档模型；
- 兼容性测试矩阵爆炸。

---

## 4. 可选路线（如确需支持）

1. **Ren'Py**：优先使用 Ren'Py 官方 Web 导出（`renpy` 的 web build），作为独立播放器，不与 yuzu-engine 混合；如果要做统一入口，可在外层做一个“游戏启动器”按引擎分发。
2. **ONScripter**：参考 ONScripter-EN 的 WebAssembly/SDL 移植，作为独立运行时；同样不建议并入 yuzu。
3. **统一体验层**：如果目标是“一个网页入口玩多个引擎”，做**外层启动器 + 引擎适配器**（yuzu / renpy-web / onscripter-web），共享标题页、设置、存档 UI；引擎内部保持独立。
4. **yuzu-engine 自身**：继续聚焦 KiriKiri/YuzuSoft XP3，优先补齐剩余 KAG 标签、TJS 子集与性能（见 `docs/PERFORMANCE-BENCHMARK.md`）。

---

## 5. 复现检查命令

```bash
unzip -l "千恋万花.apk" | grep -iE '\.xp3|libgame|\.so$' | head
unzip -l "【冷狐】素晴日.apk" | grep -iE 'nscript|\.nsa|onscripter|libmain|libgame'
unzip -l "【安卓直装】君与彼女与彼女之恋_v1.56.apk" | grep -iE 'renpython|\.rpyc|\.rpa|libmain|libgame'
```

> 结论：当前目录下新增的两个 APK 都不是 KiriKiri/XP3，**不能直接兼容**；千恋万花仍是唯一可直接验证的样本。