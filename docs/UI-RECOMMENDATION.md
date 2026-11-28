# 统一界面方案评估：HeroUI 与替代方案（2026-11-29）

- **问题**：是否用 [HeroUI](https://github.com/heroui-inc/heroui) 统一我们的界面？
- **结论**：**React 侧推荐 HeroUI v3；yuzu-web 播放器不建议为了 HeroUI 重写成 React**。统一靠“设计 token + 分栈组件库”，而不是强行一套组件跑所有前端。

---

## 1. HeroUI 现状（2026-11-29 查询）

| 项 | 值 |
|---|---|
| 仓库 | `heroui-inc/heroui`（原 NextUI） |
| Star | 约 31.3k |
| License | Apache-2.0 |
| 技术栈 | React 19 + Tailwind CSS v4 + React Aria |
| 特点 | 无 Provider、复合组件 API（`Card.Header` 等）、无障碍、AI 友好（MCP/llms.txt）、主题 token |
| 适用 | SaaS、后台/管理面板、电商、营销站、任何 React/Next.js 项目 |

HeroUI v3 的 README 明确要求 React 19 / Tailwind v4；如果现有项目还是 React 18 / Tailwind 3，需要先评估升级成本，或暂时用 HeroUI v2（NextUI）。

---

## 2. 我们当前的界面栈

| 界面 | 技术栈 | 现状 |
|---|---|---|
| `yuzu-web` 播放器 | 原生 HTML/CSS/ES Module + WASM，无构建链 | 标题屏、控制栏、侧栏、存档/回看/设置弹窗，约 1,690 行 `main.js` + `style.css` |
| lyco 管理端/工具（规划中） | 尚未定稿；此前讨论过 shadcn/AntD | 适合 React + Tailwind |
| 文档/官网 | 静态或 Next.js 均可 | HeroUI 可用于营销/文档站 |

把 `yuzu-web` 改为 React + HeroUI 的代价：

- 引入 Vite/React/Tailwind 构建链，改变“单文件静态播放器 + WASM”的部署模型；
- 需要重写标题屏、控制栏、侧栏、弹窗、事件绑定（约 600+ 行 DOM 逻辑）；
- 收益主要是视觉统一，而不是功能；当前播放器 UI 已稳定，重写风险高。

---

## 3. 推荐方案

### 3.1 推荐：设计 token 统一 + 分栈组件

1. **统一 token**（颜色、字体、圆角、阴影、动效、间距）：
   - 以 HeroUI 主题为基准，导出 CSS variables（`:root { --yuzu-bg: …; --yuzu-accent: …; --yuzu-radius: … }`）。
   - `yuzu-web` 的 `style.css` 改用这套变量；HeroUI 的 React 应用也覆盖同一组变量。
2. **React 侧**（lyco 管理端、官网、未来的桌面 UI）：用 **HeroUI v3 + Tailwind v4**，享受现成组件、无障碍和主题。
3. **原生侧**（yuzu-web）：保持原生 JS/HTML/CSS，只复用 token；如果未来需要更多组件，选 **Web Awesome / Shoelace**（Web Components，框架无关），而不是引入 React。
4. **不建议**同时维护 HeroUI + shadcn + AntD 三套组件库；选定一套 React 组件库即可。

### 3.2 如果必须“一套组件统一所有界面”

| 方案 | 代价 | 结果 |
|---|---|---|
| 全栈 React + HeroUI | 播放器重写、构建链引入 | 视觉统一，但部署复杂、回归风险高 |
| Web Components（Web Awesome） | 需要接受新组件生态；React 侧也可用 | 一套组件跨框架，但 HeroUI 的 React 生态优势丢失 |
| 只统一 token + 各栈原生组件 | 设计/维护 token 工作量 | **推荐**：低成本、风险最低、视觉可统一 |

---

## 4. 对比表

| 方案 | Star（约） | 栈 | 适合 | 不适合 |
|---|---:|---|---|---|
| HeroUI v3 | 31.3k | React 19 + Tailwind v4 + React Aria | 管理端、SaaS、Next.js、官网 | 原生 JS 播放器；React 18 旧项目需升级 |
| shadcn/ui | 129.3k | React + Tailwind（复制组件） | 想完全掌控组件源码的 React 项目 | 需要开箱即用完整组件的团队 |
| Ant Design | 100.4k | React | 企业后台、数据密集 | 营销站/轻量页面；包体较大 |
| DaisyUI | 43.0k | Tailwind 插件（纯 CSS） | 静态页/任意框架 + Tailwind | 需要复杂交互组件的场景 |
| Web Awesome | 1.4k | Web Components | 原生/多框架统一组件 | 需要成熟 React 生态与大量组件 |

> Star 数为 2026-11-29 查询，仅作参考。

---

## 5. 落地步骤（建议）

1. **先定 token**：从 HeroUI 主题提取一套 `--yuzu-*` CSS variables，先让 `yuzu-web` 的标题屏/控制栏/弹窗使用；不改变结构。
2. **React 新页面用 HeroUI**：lyco 管理端/官网从新页面开始接入，避免重写旧页面。
3. **评估播放器 React 化**：只有当需要复杂设置面板/表单/列表，且原生实现成本明显高于 React 时，才考虑把 UI 层拆成独立 React 应用（WASM 引擎仍独立）。
4. **不要混用三套库**：React 侧选 HeroUI 或 shadcn 之一；原生侧选 Web Awesome 或继续手写 + token。

---

## 6. 一句话回答

**如果“我们的界面”主要指 lyco 的 React 管理端/官网，推荐 HeroUI v3；如果包括 yuzu-web 播放器，推荐“HeroUI 设计 token + 原生播放器 + Web Awesome（按需）”，而不是为了统一把播放器重写成 React。**