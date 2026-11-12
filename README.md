# Audio Workbench

用于练习可组合音频组件的桌面项目，使用 Tauri 2、React、TypeScript、Vite 和 Ant Design。

## 页面与能力

最左侧功能导航目前提供文生音入口；点击可返回当前配音页面。其右侧导航：

- **开始配音**：整段文本生成 WAV，保存后手动播放。
- **流式配音**：完整文本输入，音频边生成边试听，正常结束后保存完整 WAV。
- **历史记录**：可折叠列表，点击回听并查看原文、模型、音色、风格和记录时间。

两个配音页面分别保留本次会话的草稿和音频预览，不会互相覆盖。切换历史也不改写草稿；文件播放器离开页面时停止播放。默认窗口 1200 × 860，窄视口自动调整布局。

界面从左侧功能栏到侧栏、右侧工作区使用逐渐变亮的中性灰，内部编辑、试听面板进一步提亮；工作区顶部和右侧贴齐窗口，不使用装饰性分隔线。绿色主要用于选中态和操作强调，菜单与历史记录选中底色深于外层背景，悬停时保持选中色。常态仅保留字段、操作和必要状态；保存位置按需展开，文件缺失时自动显示。输入框关闭过渡与动画，聚焦时保留浅灰绿 1px 边框，不显示黑色外轮廓或阴影；选择框与按钮保留内侧 1px 焦点轮廓。错误与取消提示不隐藏。

固定模型为 `mimo-v2.5-tts`，默认音色“苏打”。支持冰糖、茉莉、苏打、白桦、Mia、Chloe、Milo、Dean、mimo_default。默认风格为“用自然、亲切的语气朗读，语速适中。”；清空后不附加风格指令。

本地导入只用于试听，不上传、不写入历史；替换文件或关闭页面时释放临时 Blob URL。当前未实现多供应商。

## 历史记录管理

在左侧历史条目上右键，使用应用自己的菜单；右键会选中对应记录，不显示浏览器默认菜单。详情页不放管理按钮。

- **重命名**：名称去除首尾空白，允许 1–120 个 Unicode 字符。只改展示标题，不改文件名、原文或生成参数，侧栏同步更新。
- **导出音频**：打开系统保存对话框，复制完整 WAV 字节到选定位置；取消对话框不报错、不生成文件，不改内部记录或源文件。不能导出到应用托管音频目录。
- **删除**：二次确认后永久删除记录和对应托管文件（如存在）。已导出的副本和本地导入文件不受影响；首页草稿保留。
- **刷新状态**：重新检查文件。文件缺失时禁止播放／导出，但仍可重命名和删除记录；还原后刷新即可回听。

选择记录时也会读取最新状态。历史标题旁的刷新图标用于重新读取整个列表。异步操作按记录锁定，过期列表不会覆盖较新的重命名或删除结果。

删除先在 SQLite 事务中执行 SQL，再删除托管文件并提交；SQL 或文件删除失败时保留可重试的记录。数据库与文件系统不能跨资源保证断电原子性，极端提交失败可能留下文件缺失记录，可再次删除清理。导出通过目标目录内临时文件复制完成后替换，不在复制失败时截断已有目标。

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

- `src/App.tsx`：通用容器接口 `AppProps`，只接收 `children`、`className`、`style` 等原生容器属性；没有菜单、页面、导航或业务样式依赖。
- `src/AudioWorkbench.tsx`：当前音频应用的使用方，组合默认侧栏、页面、弹窗和控制器。`main.tsx` 挂载它，默认布局样式位于 `AudioWorkbench.css`。
- `src/hooks/useSpeechHistory.ts`：历史读取、选择、操作锁和并发快照；通过回调通知使用方更新预览，不依赖布局、播放器或草稿。
- `src/hooks/useRecordNotifications.ts`：按记录隔离的通知状态。
- `src/hooks/useSpeechDrafts.ts`：两个配音页的草稿、音频来源和 Blob 生命周期。
- `src/hooks/useSpeechGeneration.ts`：配置、生成状态、重复提交保护、流式会话与取消；成功后返回记录给使用方。
- `src/components/HistoryRecordMenu.tsx`：独立历史右键菜单，接收记录和操作回调，不调用原生 API。
- `src/components/WorkbenchSidebar.tsx`：默认侧栏的展示与折叠状态；导航行为由使用方传入。
- `src/components/HistoryRecordDialogs.tsx`：独立重命名／删除弹窗，管理表单和确认生命周期。
- `src/components/NoticeMessage.tsx`、`RecordNotifications.tsx`、`SpeechServiceStatus.tsx`：通知及服务状态展示，不承担业务操作。
- `src/components/HistoryDetail.tsx`：只展示记录、通知和播放器，不再管理菜单、表单或弹窗。
- `src/components/SpeechWorkspace.tsx`：配音表单与试听视图；业务状态和操作由使用方传入。
- `src/api/speech.ts`：类型化的原生命令与 Channel 入口。
- `src/audio/PcmPlayer.ts`：Web Audio 的 PCM 转换、排队、播放时钟、音量与资源释放，不调用模型或保存历史。
- `src/components/RealtimeAudioPlayer.tsx`、`AudioPreview.tsx`：实时和文件播放展示。
- `src/types.ts`：记录、预览、草稿、通知与历史操作的共享数据契约。
- `src-tauri/src/tts.rs`：MiMo 客户端、认证、共享请求构造、普通 WAV 响应。
- `src-tauri/src/tts_stream.rs`：增量 SSE 解码、音频 Base64 解码、采样对齐与结束校验。
- `src-tauri/src/generation.rs`：不依赖 Tauri 的生成任务，负责调用、取消／提交边界、包确认和历史持久化。
- `src-tauri/src/history.rs`：SQLite 记录、WAV 保存、流式临时文件、重命名／导出／删除及文件归属校验。
- `src-tauri/src/lib.rs`：薄命令适配、二进制通道与窗口关闭时取消任务。

### 由使用方定义布局

`App` 不提供默认导航或页面选择规则，也不导入音频工作台样式。使用方可以直接用组件、CSS Grid 或 Flex 定义布局，而不修改 `App.tsx`：

```tsx
import type { ReactNode } from "react";
import App from "./src/App";

interface ConsumerLayoutProps {
  navigation: ReactNode;
  content: ReactNode;
}

export function ConsumerLayout({ navigation, content }: ConsumerLayoutProps) {
  return (
    <App style={{ display: "grid", gridTemplateColumns: "16rem minmax(0, 1fr)" }}>
      <aside>{navigation}</aside>
      <main>{content}</main>
    </App>
  );
}
```

`AudioWorkbench` 仅是当前项目的默认使用实现，不是所有使用方必须继承的布局。其他使用方可独立组合历史菜单、通知、弹窗和配音视图；控制器在所属模块导出显式命名的接口。

## 文件与历史

应用数据目录中，`history.sqlite3` 存元数据，`audio/` 存 WAV。文件独立命名、不覆盖，不自动清理已保存记录。新标题为原文规范化后的前 32 个字符。历史含原文及生成参数，属于本地明文数据。

Windows 默认音频目录为 `%APPDATA%\com.audio-workbench.app\audio`。返回给界面与播放器的普通 Windows 路径不带 `\\?\` 前缀；必须使用扩展格式的长路径或特殊路径保留前缀。实际存储目录不变，已有历史无需迁移。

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
- `get_speech_record({ id })` → `SpeechRecord`，读取最新元数据和文件存在状态。
- `rename_speech_record({ id, title })` → `SpeechRecord`，只更新标题。
- `export_speech_record({ id })` → `string | null`，系统对话框选择后返回实际导出路径；取消返回 `null`。前端不提供任意写入路径。
- `delete_speech_record({ id })` → `void`，删除指定记录与托管文件；文件缺失也可删除记录。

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
- `cargo test --lib`：Windows 下 34 个测试通过，覆盖 SSE／任务／WAV／历史及管理操作，包含文件锁导致删除／替换失败的保留与回滚。
- `npm run build` 通过，仍有单包超过 500 KB 的体积提示。
- 实际 Windows 桌面流式请求：生成尚未完成时，已收到 3.4 秒、试听 0.4 秒，待播放 2.9 秒。
- 成功流式 WAV 为 24kHz／单声道／16 位，时长 12.32 秒，能从历史回听；末尾播完后没有自动重播。
- 停止试听后仍保存完整记录；收到 PCM 后取消，不增加历史、不残留 `.part`，保留上一段音频。
- 两个配音菜单草稿及预览独立，切换页面停止旧文件播放；760px 视口无横向溢出。
- 实际桌面右键菜单完成重命名与校验、取消删除、系统对话框导出；导出 WAV 与原件字节一致。
- 验证文件移除／还原后的刷新、缺失文件禁用导出、删除存在／缺失文件的记录；已导出副本、本地试听和草稿保持不变。
- 桌面验证仅操作本次创建的两个 WAV，未修改或删除已有用户音频，也未调用收费模型。
- 前端组件重构后验证右键菜单、重命名校验、按记录隔离的通知、删除失败提示、文件恢复、最终删除，以及两页草稿与本地音频保留。未改动后端或调用收费模型。

尚未验证安装包、其他操作系统、所有上游错误状态的真实响应或异常断电恢复。
