# Audio Workbench

用于练习可组合音频组件的桌面项目，使用 Tauri 2、React、TypeScript、Vite 和 Ant Design。

## 当前能力

- 输入文本，选择 MiMo 音色及可选朗读风格，生成 WAV 后在右侧手动播放。
- 左侧导航提供“开始配音”和可折叠“历史记录”；点击历史条目，右侧显示播放器、原文、模型、音色、风格与记录时间。
- 固定使用 `mimo-v2.5-tts`，默认音色为“苏打”；支持冰糖、茉莉、苏打、白桦、Mia、Chloe、Milo、Dean、mimo_default。
- 默认风格为“用自然、亲切的语气朗读，语速适中。”；清空风格后不发送风格消息。
- 生成时锁定输入与重复提交，失败保留文本和已有音频，不自动重试。
- 生成文件保存在应用数据目录的 `audio/` 下，使用独立文件名，不覆盖已有音频；界面显示完整路径。文件会保留，不自动清理。
- 历史元数据保存在应用数据目录的 `history.sqlite3`，音频仍单独保存；重启后可以继续回听。
- 启动时收录已有 WAV，保留未知原文与参数，不推测历史信息；新记录标题取原文规范化后的前 32 个字符。
- 切换历史不会改写首页草稿或当前音频；折叠列表不会取消选中记录。文件缺失时保留记录并提示。
- 支持导入本地音频试听，不上传导入的文件；替换文件时释放临时 Blob URL。
- 默认桌面窗口为 1200 × 860；侧栏与功能区独立滚动，窄视口自动调整布局。

当前为完整生成后播放，不支持流式输出、生成取消、多供应商或历史记录重命名／删除／导出。本地导入仅用于临时试听，不写入历史。

## 环境与启动

需要 Node.js 22.12+（或兼容更新版本）、npm、Rust stable 和 Cargo。Windows 还需要 Microsoft C++ Build Tools（桌面 C++ 开发、Windows SDK）与 Microsoft Edge WebView2 Runtime。其他系统参见 [Tauri 环境准备](https://v2.tauri.app/start/prerequisites/)。

Rust 使用 `MIMO_API_KEY`，优先读取进程环境变量；Windows 下未设置时读取当前用户 `HKCU\Environment` 中的同名变量，与参考 demo 保持一致。密钥不进入 React、请求结果、日志或项目文件。

在 PowerShell 中安全配置当前终端并启动：

```powershell
$secret = Read-Host '请输入 MiMo API Key' -AsSecureString
$env:MIMO_API_KEY = [System.Net.NetworkCredential]::new('', $secret).Password
Remove-Variable secret
npm install
npm run tauri dev
```

如果已经配置 Windows 用户环境变量，可以直接执行 `npm install` 和 `npm run tauri dev`。配置状态仅表示找到了密钥，不代表认证或套餐权限已经通过；真实调用会显示认证、权限、额度或网络错误。生成会消耗 MiMo 额度。

```bash
npm run dev         # 网页预览：文本编辑和本地试听可用，模型生成不可用
npm run build       # TypeScript 检查与前端生产构建
npm run tauri build # 构建桌面应用及安装包
```

## 模块边界

- `src/App.tsx`：侧栏导航、首页草稿、生成请求与历史列表状态。
- `src/types.ts`：前后端共享的历史记录数据契约。
- `src/components/HistoryDetail.tsx`：历史记录详情，不修改首页草稿。
- `src/components/AudioPreview.tsx`：音频信息、生成文件路径、本地导入和原生播放控件。
- `src-tauri/src/tts.rs`：独立于 Tauri 的 MiMo 客户端、密钥读取、请求与响应解码，不处理文件。
- `src-tauri/src/history.rs`：SQLite 历史、WAV 保存与失败清理、旧文件收录和文件存在状态。
- `src-tauri/src/lib.rs`：Tauri 命令适配、应用数据目录解析；文件和数据库操作在阻塞任务中执行。
- `src-tauri/tauri.conf.json`：窗口配置；音频 asset 协议仅允许读取 `$APPDATA/audio/**`。

### 原生命令

- `get_tts_status()` → `{ configured: boolean }`，只返回配置状态。
- `generate_speech({ text, voice, style })` → `SpeechRecord`，返回已保存文件及其完整记录。
- `list_speech_history()` → `SpeechRecord[]`，按记录时间从新到旧返回。
- `SpeechRecord` 包含 `id`、`title`、`createdAt`（毫秒时间戳）、`text`、`model`、`voice`、`style`、`path`、`fileName`、`fileExists`。旧文件未知的生成参数为 `null`。
- 错误通过可读字符串拒绝返回；空白文本及不支持的音色在请求前拒绝。

前端通过 `convertFileSrc(path)` 播放，音频不通过 Base64 或字节数组再次跨 IPC 传输。

文件写入成功但记录插入失败时，会清理本次新文件，不删除已有音频。应用意外退出留下的 WAV 会在下次启动时作为旧文件收录。历史数据库包含原文与生成参数，均为本地明文数据；密钥不保存到历史中。

### MiMo 请求契约

参考 `E:/Coding/mimo-tts/tts.py`，不依赖 Python 运行时：

- `tp-` / `ttp-` 密钥使用 `https://token-plan-cn.xiaomimimo.com/v1/chat/completions`；其他密钥使用 `https://api.xiaomimimo.com/v1/chat/completions`。
- Bearer 认证；模型为 `mimo-v2.5-tts`，音频格式为 `wav`。
- 可选风格放在 `user` 消息，朗读文本放在 `assistant` 消息。
- 解码 `choices[0].message.audio.data`，校验 Base64 与 RIFF/WAVE 标识后保存。
- 请求超时 120 秒、连接超时 15 秒，不重试、不跟随重定向。

[MiMo 官方语音合成文档](https://mimo.mi.com/docs/zh-CN/quick-start/usage-guide/audio/speech-synthesis-v2.5)

## 已验证

- `npm run build` 完成；存在前端单包超过 500 KB 的体积提示。
- Rust 编译并启动实际 Windows 桌面应用。
- 在实际桌面中验证历史折叠、选择、原始信息展示与回听，返回首页保留未提交草稿。
- 真实生成一段音频并保存完整历史；重启应用后确认相同 ID、参数、文件及播放时长仍可读取。
- 检查 1200px、760px 与 390px 视口，未出现横向溢出。
- `cargo test --lib history::tests`：3 个测试通过，覆盖历史持久化与文件缺失、旧文件幂等收录、插入失败时仅清理新文件。

尚未验证安装包构建、其他操作系统及上游各种错误状态的真实响应。
