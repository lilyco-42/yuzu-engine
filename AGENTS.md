# AGENTS.md

## Mission
Evolve Yuzu into a Rust-first multi-engine resource and runtime framework, preserving existing XP3/KAG/M2 behavior. Lilyco WebView is the lightweight cross-platform host. Resource extraction is not runtime compatibility.

## Roadmap
- P0: APK/ZIP and directory VFS, engine detection, XP3/TLG/PSB/PIMG/SCN/KAG, Ren'Py RPA/RPYC, ONScripter NSA/SAR/NS2, RPG Maker MV/MZ.
- P1: Artemis PFS/PF8, YU-RIS YPF/YBN, BGI, CatSystem2, Siglus, RealLive, Majiro, AdvHD, NeXAS, Nitro+, AliceSoft, CMVS, RGSS.
- P2: QLIE, Kaguya, IGA, Softpal, Eushully, Entis, Silky, AI5WIN, EAGLS, PJADV, Neko, SystemNNN, Triangle, ShiinaRio, Escude, BiShop, FVP, EXHIBIT, Liar-soft, CIRCUS.
- P3: Unity, Godot, Unreal, GameMaker, Cocos2d, HTML5, Wolf RPG, TyranoBuilder.
- Track per-format L0 detect, L1 index, L2 preview, L3 scenario, L4 playable, L5 verified. Never infer support from extension alone.

## Architecture
Keep existing crates and ABI stable. Introduce VFS and format registry before adapters. Use bounded random-access readers, lazy decompression, streaming and independent chunk caches. ZIP stored entries can use offsets; deflated entries need bounded streaming or cache. Prefer existing zip/flate2 dependencies; evaluate rawzip, binrw, encoding_rs, image, moka, zstd and relevant archive crates with license and Android build checks. Separate native runtimes from parsers; no execution of imported APK code. Use feature flags and optional runtime packages.

## Fixtures and security
Use synthetic fixtures, upstream open-source demos and user-owned or explicitly authorized local game files. Telegram searches may discover authorized samples; verify provenance before downloading. Never upload commercial game assets, private chat data, credentials or signing keys. Keep fixtures outside git; local paths via environment variables. Existing local test set: three APKs in AyuGram Desktop (XP3, Ren'Py, NSA). Treat all archives as untrusted: bound allocations, decompression, recursion and file counts; reject traversal, symlinks and ambiguous duplicate names. No automatic execution. Do not evaluate untrusted pickle or game scripts during preview.

## Verification
Run cargo fmt --all -- --check, cargo test --workspace --locked, targeted parser tests and Android ARM64 build before release. Add malformed/truncated/oversized fixtures and regression tests. Benchmark index time, first preview, peak RSS, extra disk bytes and cold/warm reads; report actual measurements. Preserve existing game behavior. Goals: index under 1s, preview under 500ms, bounded 128 MiB memory and 256 MiB cache defaults (not measured guarantees). Use stable signed host releases. Document blockers and distinguish implemented, tested and planned features.
