# Audio Workbench

用于练习可组合音频组件的桌面项目，使用 Tauri 2、React、TypeScript、Vite 和 Ant Design。

当前仅完成项目初始化：保留模板的 React → Rust 通信示例，尚未接入音频处理、语音生成或模型服务。

界面统一使用 Ant Design 的表单、按钮、卡片和提示组件，入口配置中文语言包与样式重置；`App.css` 仅保留页面布局，不另建组件样式体系。

## 环境要求

- Node.js 22.12+（或兼容的更新版本）与 npm。
- Rust stable 与 Cargo。
- Windows：Microsoft C++ Build Tools（桌面 C++ 开发工作负载、Windows SDK）与 Microsoft Edge WebView2 Runtime。
- 其他系统的原生依赖见 [Tauri 环境准备](https://v2.tauri.app/start/prerequisites/)。

## 启动

```bash
npm install
npm run tauri dev
```

在桌面窗口输入名字，点击“测试通信”，即可调用 Rust 的 `greet` 命令并显示返回结果。

```bash
npm run dev       # 仅运行网页界面；没有 Tauri 环境，不能调用 Rust 命令
npm run build     # TypeScript 检查与前端生产构建
npm run tauri build # 构建桌面应用及安装包
```

## 目录与边界

- `src/`：React 界面，目前由 `App.tsx` 演示前后端通信。
- `src-tauri/src/`：Rust 桌面入口和 Tauri 命令。
- `src-tauri/tauri.conf.json`：窗口、开发服务器及打包配置。
- `public/`：前端静态资源。

后续音频核心应独立于 React 和 Tauri 命令；界面负责交互，命令负责适配，核心负责音频能力。暂不预建空模块、插件系统或工作流引擎。

## 已验证

- `npm run build` 完成。
- `npm run tauri dev` 完成 Rust 编译并启动 Windows 桌面窗口。
- 在实际桌面 WebView 中点击“测试通信”，收到 Rust 返回的问候语。

尚未验证安装包构建。
