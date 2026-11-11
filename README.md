# Audio Workbench

用于练习可组合音频组件的桌面项目，使用 Tauri 2、React、TypeScript、Vite 和 Ant Design。

## 页面与能力

左侧导航：

- **开始配音**：整段文本生成 WAV，保存后手动播放。
- **流式配音**：完整文本输入，音频边生成边试听，正常结束后保存完整 WAV。
- **历史记录**：可折叠列表，点击回听并查看原文、模型、音色、风格和记录时间。

两个配音页面分别保留本次会话的草稿和音频预览，不会互相覆盖。切换历史也不改写草稿；文件播放器离开页面时停止播放。默认窗口 1200 × 860，窄视口自动调整布局。

固定模型为 `mimo-v2.5-tts`，默认音色“苏打”。支持冰糖、茉莉、苏打、白桦、Mia、Chloe、Milo、Dean、mimo_default。默认风格为“用自然、亲切的语气朗读，语速适中。”；清空后不附加风格指令。

本地导入只用于试听，不上传、不写入历史；替换文件或关闭页面时释放临时 Blob URL。当前未实现多供应商、历史重命名／删除／导出。

## 流式试听

- 点击“生成并实时试听”后等待首段音频，收到 PCM 后自动播放；首段仍有模型生成延迟。
- 实时区域分别显示生成状态、已接收时长、已试听时长和待播放时长，不使用模拟进度。
- **停止试听**：只停止本次实时播放，后续数据不再排入播放缓冲；请求、完整文件与历史保存继续。
- **取消生成**：终止本地上游请求、立即停止试听，清理本次未提交文件，不写入历史。上游计费仍由平台决定。
- 进入保存阶段后不能取消；取消和提交竞争时只有一方生效，已经开始提交的结果正常保存。
- 生成结束与播放结束独立：文件可能已保存，但实时播放器还在播末尾。不会自动重复播放保存的 WAV。
- 播放已保存文件、导入本地音频、切换页面或开始新任务时停止之前的实时试听，避免声音重叠。
- 实时试听支持音量、静音和停止，不提供暂停／恢复。Web Audio 需由生成按钮的用户操作启动。

PCM 固定为 24kHz、单声道、16 位有符号小端。每个 IPC 音频包最多 48,000 字节（1 秒），前端最多提前排队约 3 秒；接收确认提供背压，不在内存累计整段音频。30 秒未收到音频包确认会结束该任务，避免渲染页面断开后任务永远挂起。

## 环境与启动

需要 Node.js 22.12+（或兼容更新版本）、npm、Rust stable 和 Cargo。Windows 需要 Microsoft C++ Build Tools（桌面 C++ 开发、Windows SDK）与 Microsoft Edge WebView2 Runtime。其他系统参见 [Tauri 环境准备](https://v2.tauri.app/start/prerequisites/)。

Rust 优先读取进程环境变量 `MIMO_API_KEY`；Windows 下未配置时读取当前用户 `HKCU\Environment` 中的同名变量。密钥不进入 React、历史、日志或项目文件。

在 PowerShell 安全配置当前终端并启动：

```powershell
$secret = Read-Host '请输入 MiMo API Key' -AsSecureString
$env:MIMO_API_KEY = [System.Net.NetworkCredential]::new('', $secret).Password
Remove-Variable secret
npm install
npm run tauri dev
```

已配置 Windows 用户环境变量时，可直接安装依赖并启动。界面“MiMo 已配置”只表示找到了密钥，不代表已验证认证和套餐权限。真实请求消耗 MiMo 额度，失败不会自动重试。

```bash
npm run dev          # 网页预览：文本编辑、本地试听；不能请求模型或读取历史
npm run build        # TypeScript 检查与前端构建
npm run tauri build  # 构建桌面应用及安装包
```

## 模块边界

- `src/App.tsx`：菜单、各页草稿／文件预览、历史列表；不直接发起生成 IPC。
- `src/hooks/useSpeechGeneration.ts`：配置、生成状态、重复提交保护、流式会话与取消；成功后返回记录给页面。
- `src/api/speech.ts`：类型化的原生命令与 Channel 入口。
- `src/audio/PcmPlayer.ts`：Web Audio 的 PCM 转换、排队、播放时钟、音量与资源释放，不调用模型或保存历史。
- `src/components/RealtimeAudioPlayer.tsx`：实时播放状态及控制。
- `src/components/AudioPreview.tsx`：已保存／本地文件的原生播放器与导入。
- `src/components/HistoryDetail.tsx`、`src/types.ts`：历史详情与记录契约。
- `src-tauri/src/tts.rs`：MiMo 客户端、认证、共享请求构造、普通 WAV 响应。
- `src-tauri/src/tts_stream.rs`：增量 SSE 解码、音频 Base64 解码、采样对齐与结束校验。
- `src-tauri/src/generation.rs`：不依赖 Tauri 的生成任务，负责调用、取消／提交边界、包确认和历史持久化。
- `src-tauri/src/history.rs`：SQLite 记录、WAV 保存、流式临时文件和失败清理。
- `src-tauri/src/lib.rs`：薄命令适配、二进制通道与窗口关闭时取消任务。

## 文件与历史

应用数据目录中，`history.sqlite3` 存元数据，`audio/` 存 WAV。文件独立命名、不覆盖，不自动清理已保存记录。新标题为原文规范化后的前 32 个字符。历史含原文及生成参数，属于本地明文数据。

启动时幂等收录已有 WAV，未知原文／音色等字段保持 `null`；缺失文件保留记录并提示。

流式生成先增量写入 `.part`，确认有完整 PCM 和正常结束标记后，补齐 WAV 头并提交历史。正常取消／失败清理本次文件，保留此前音频。硬退出可能留下 `.part`，但它不会作为成功历史导入。

流式文件通过同目录硬链接安全发布，确保不覆盖已有目标，因此音频目录所在文件系统必须支持硬链接（常规 Windows NTFS 应用数据目录支持）。不支持时返回错误并清理本次文件，不降级为覆盖写入。记录插入失败也会清理本次发布的 WAV。

### 原生命令

- `get_tts_status()` → `{ configured: boolean }`
- `generate_speech({ text, voice, style })` → `SpeechRecord`，整段生成并保存。
- `generate_speech_stream({ text, voice, style, onAudio, onEvent })` → `SpeechRecord`，正常完成后才返回记录。
- `onAudio`：`Channel<ArrayBuffer>`，有序原始 PCM，不传 Base64 或 JSON 数组。
- `onEvent`：`{ taskId, phase }`，阶段为 `requesting`、`streaming`、`saving`；任务先注册，再发送首个事件。
- `acknowledge_speech_audio({ taskId, sequence })`：确认已接受该 PCM 包，序号从 1 开始；每包确认后发送下一包。
- `cancel_speech({ taskId })` → `boolean`，表示是否接受取消；已结束／提交中的任务返回 `false`。取消成功的生成请求以字符串“已取消生成”拒绝。
- `list_speech_history()` → `SpeechRecord[]`，按记录时间从新到旧返回。

`SpeechRecord` 含 `id`、`title`、`createdAt`（毫秒）、`text`、`model`、`voice`、`style`、`path`、`fileName`、`fileExists`。已保存文件通过 `convertFileSrc(path)` 回听，asset 访问仅允许 `$APPDATA/audio/**`。

### MiMo 契约

参考 `E:/Coding/mimo-tts`，不依赖 Python：

- `tp-` / `ttp-` 密钥使用 `https://token-plan-cn.xiaomimimo.com/v1/chat/completions`，其他密钥使用 `https://api.xiaomimimo.com/v1/chat/completions`。
- Bearer 认证，风格放 `user` 消息，朗读文本放 `assistant` 消息。
- 普通请求使用 WAV，解码 `choices[0].message.audio.data`；流式使用 `stream: true`、`pcm16` 和 SSE `choices[].delta.audio.data`。
- 流式校验分块、Base64、采样边界和结束标记；提前断开、无音频、残缺采样不作为成功文件提交。
- 连接超时 15 秒，读取空闲超时 120 秒；普通请求另有 120 秒总超时，流式不设总时长上限。无自动重试或重定向。

[MiMo 官方语音合成文档](https://mimo.mi.com/docs/zh-CN/quick-start/usage-guide/audio/speech-synthesis-v2.5)

## 已验证

- 重构后真实整段生成、保存和历史回听正常。
- `cargo test --lib`：21 个测试通过，覆盖 SSE 分片／截断、ACK、取消与提交竞争、WAV、历史及清理。
- `npm run build` 通过，仍有单包超过 500 KB 的体积提示。
- 实际 Windows 桌面流式请求：生成尚未完成时，已收到 3.4 秒、试听 0.4 秒，待播放 2.9 秒。
- 成功流式 WAV 为 24kHz／单声道／16 位，时长 12.32 秒，能从历史回听；末尾播完后没有自动重播。
- 停止试听后仍保存完整记录；收到 PCM 后取消，不增加历史、不残留 `.part`，保留上一段音频。
- 两个配音菜单草稿及预览独立，切换页面停止旧文件播放；760px 视口无横向溢出。

尚未验证安装包、其他操作系统、所有上游错误状态的真实响应或异常断电恢复。
