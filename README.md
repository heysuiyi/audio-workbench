# Audio Workbench

用于练习可组合音频组件的桌面项目，使用 Tauri 2、React、TypeScript、Vite 和 Ant Design。

当前为文生音频工作区的前端设计，尚未接入模型 API。使用 Ant Design 组件、中文语言包和统一主题，`App.css` 负责布局与工作区视觉。

- 左侧：多行文本编辑、示例填入、清空、字符计数，以及标记为“待接入”的小米 TTS 模型配置。
- 右侧：音频空状态、本地音频导入、文件名与时长、原生播放器。
- 当前“生成音频”按钮禁用，不会发起模型请求或模拟生成结果。
- 本地音频通过临时 Blob URL 试听，不会上传；替换文件或卸载组件时释放 URL。
- 默认桌面窗口为 1200 × 860；窄网页视口自动切换为上下布局。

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

在左侧编辑文本；在右侧点击“导入本地音频”，选择 WAV、MP3 等受当前 WebView 支持的音频后试听。

```bash
npm run dev       # 仅运行网页界面，可使用文本编辑与本地音频试听
npm run build     # TypeScript 检查与前端生产构建
npm run tauri build # 构建桌面应用及安装包
```

## 目录与边界

- `src/App.tsx`：工作区布局与文本编辑。
- `src/components/AudioPreview.tsx`：本地文件选择、临时音频资源与播放。
- `src-tauri/src/`：Rust 桌面入口，保留模板命令但界面不再调用。
- `src-tauri/tauri.conf.json`：窗口、开发服务器及打包配置。
- `public/`：前端静态资源。

后续音频核心应独立于 React 和 Tauri 命令；界面负责交互，命令负责适配，核心负责音频能力。暂不预建空模块、插件系统或工作流引擎。

## 已验证

- `npm run build` 完成。
- `npm run tauri dev` 完成 Rust 编译并启动 Windows 桌面窗口。
- 在实际桌面 WebView 中验证示例填入、清空、多行文本与字符计数。
- 导入 12 秒 WAV，确认时长、播放进度推进、静音和暂停。
- 检查 1200px、760px 与 390px 视口布局，没有横向溢出。

尚未验证安装包构建。
