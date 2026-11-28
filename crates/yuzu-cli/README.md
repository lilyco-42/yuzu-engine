# yuzu-cli

Project2(柚子社)引擎命令行工具 —— PSB / SCN / PIMG / TLG / XP3 检视与提取。

## 安装

```bash
cargo install --path crates/yuzu-cli
```

## 用法

```bash
# 傻瓜模式:一个 APK 一条命令,自动开浏览器玩
yuzu-cli 千恋万花.apk

# 或直接指定数据目录
yuzu-cli web --data 你的数据目录/

# 检视 / 提取
yuzu-cli xp3 list 归档.xp3
yuzu-cli scn dump 剧本.scn --lang cn
```

预编译二进制见 [GitHub Releases](https://github.com/lilyco-42/yuzu-engine/releases)，完整用法见仓库 [README](../../README.md)。
