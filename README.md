# Audio Workbench

用于练习可组合音频组件的桌面项目，使用 Tauri 2、React、TypeScript、Vite 和 Ant Design。

## 原生端代码组织

`src-tauri/src/lib.rs` 仅声明模块并保留桌面／移动端共用的 `run` 入口，启动装配集中在 `config/`：

- `config/mod.rs`：组合配置并启动 Tauri。
- `plugin_config.rs`：注册原生插件。
- `database_config.rs`：确定 SQLite 路径并执行启动迁移。
- `mimo_config.rs`：创建 HTTP 客户端并提供按请求读取的密钥，保留进程环境变量优先、Windows 用户环境变量回退。
- `service_config.rs`：初始化服务并注入 Tauri 状态。
- `command_config.rs`：统一注册前端命令，保持命令名称、参数和成功返回结构不变。
- `lifecycle_config.rs`：窗口销毁时取消生成任务并清理编辑会话。

命令实现位于 `controller/`，按配音、音频编辑、历史管理分为三个 Controller，保留原生对话框和 IPC 通道适配，由 `config/command_config.rs` 统一注册。`service/speech/` 负责配音生成与任务控制，`service/audio_edit/` 负责编辑流程、会话资源及音频处理，`service/history/` 负责历史规则与数据库／文件事务编排。跨层数据类型集中在 `model/`。`database/` 封装连接工厂与启动迁移；`repository/` 仅处理 SQL、参数绑定和记录映射，不操作文件、不创建连接或提交事务。目录安全、文件导出和 WAV 临时资源位于 `storage/audio/`。配音、编辑及历史命令共用同一个历史服务。每次操作仍独立打开 SQLite 连接，不引入连接池或全局连接锁。`setup` 和 `invoke_handler` 分别只在一处注册。

## 错误处理

原生端各层使用 `error/` 中的 `AppError` 与 `AppResult`；错误码在失败发生处确定，不根据提示文字推断。命令失败统一返回 `{ "code": "audio_not_found", "message": "音频文件不存在或不可用，请刷新状态" }`，前端调用边界将其规范化为应用错误。取消生成通过 `cancelled` 错误码识别，不依赖中文提示。

底层 IO、SQLite、网络和解码错误保留为内部原因，不进入 IPC 消息；前端不接收原始路径、SQL、请求 URL 或认证细节。批量导入保留成功素材，每个失败项返回 `{ name, code, message }`。未知或非结构化的原生调用错误使用通用提示，不直接展示诊断文本。

各功能仍负责自己的提示、状态恢复和资源释放，不增加全局弹窗；数据库事务和文件清理规则不变。此机制不捕获或吞掉程序缺陷导致的 panic；发布构建仍使用 `panic = "abort"`。

## 页面与能力

最左侧功能导航提供文生音和音频编辑入口，两个功能的历史记录彼此独立。文生音侧栏：

- **开始配音**：整段文本生成 WAV，保存后手动播放。
- **流式配音**：完整文本输入，音频边生成边试听，正常结束后保存完整 WAV。
- **历史记录**：可折叠列表，点击回听并查看原文、模型、音色、风格和记录时间。

两个配音页面分别保留本次会话的草稿和音频预览，不会互相覆盖。切换历史也不改写草稿；文件播放器离开页面时停止播放。默认窗口 1200 × 860，窄视口自动调整布局。

音频编辑可导入本地 WAV、MP3、AAC-LC／ALAC M4A，或从两类历史中导入素材；仅支持单声道和双声道。导入仅加入素材库，拖入时间线才创建片段，同一素材可重复拖入。统一多轨时间线不设“拼接／混音”模式：同轨片段首尾吸附衔接，不允许重叠；跨轨时间重叠即同时播放，空白位置输出静音。拖片段移动或换轨，拖两端裁剪，轨道间隙可新建轨道；Alt 暂停吸附，Esc 取消，方向键调整 10ms、Shift 调整 1s。拖动期间仅显示候选预览，松手一次提交，可撤销／重做；不覆盖或自动推走其他片段。时间线支持缩放和边缘自动滚动，属性面板可输入精确的素材起止、时间线位置及音量。试听和保存使用同一 Rust 渲染器，超限时提示削波，可降低音量后重新保存。

编辑区使用平铺的素材库、属性面板和时间线，减少嵌套边框；历史音频选中即导入。素材拖动先显示跟随指针的卡片，进入时间线后切换为波形落点预览，区域外松手取消；靠近边缘可连续滚动时间线及外层工作区。试听全部和保存集中在时间线工具栏；片段试听、复制和删除放入右键菜单，也可用 Shift+F10 打开，Ctrl／⌘+D 复制、Delete 删除。裁剪手柄在悬停、选中或键盘聚焦时强调。

工程和素材仅保留在当前应用会话，切换功能不会丢失，重启后不恢复。删除时间线片段不会移除素材库中的素材，撤销也无需重新导入；退出编辑器时统一释放会话素材。保存的 48kHz 双声道 16 位 WAV 单独存入编辑历史，可回听、重命名、导出和删除；不会改写源文件或配音历史。网页预览不支持音频编辑。

界面从左侧功能栏到侧栏、右侧工作区使用逐渐变亮的中性灰，内部编辑、试听面板进一步提亮；工作区顶部和右侧贴齐窗口，不使用装饰性分隔线。绿色主要用于选中态和操作强调，菜单与历史记录选中底色深于外层背景，悬停时保持选中色。常态仅保留字段、操作和必要状态；保存位置按需展开，文件缺失时自动显示。输入框关闭过渡与动画，聚焦时保留浅灰绿 1px 边框，不显示黑色外轮廓或阴影；选择框与按钮保留内侧 1px 焦点轮廓。错误与取消提示不隐藏。

固定模型为 `mimo-v2.5-tts`，默认音色“苏打”。支持冰糖、茉莉、苏打、白桦、Mia、Chloe、Milo、Dean、mimo_default。默认风格为“用自然、亲切的语气朗读，语速适中。”；清空后不附加风格指令。

配音页的本地导入只用于试听，不上传、不写入历史；替换文件或关闭页面时释放临时 Blob URL。音频编辑中的素材也不上传，只有明确保存的成品写入编辑历史。当前未实现多供应商。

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
- `src/hooks/useAudioHistory.ts`：按功能隔离的历史读取、选择、操作锁和并发快照；通过回调通知使用方更新预览，不依赖布局、播放器或草稿。
- `src/hooks/useRecordNotifications.ts`：按记录隔离的通知状态。
- `src/hooks/useSpeechDrafts.ts`：两个配音页的草稿、音频来源和 Blob 生命周期。
- `src/hooks/useSpeechGeneration.ts`：配置、生成状态、重复提交保护、流式会话与取消；成功后返回记录给使用方。
- `src/editor/types.ts`：素材／片段／轨道、编辑视图接口与 `AudioEditPort` 端口；不依赖 React 或 Tauri。
- `src/editor/timeline.ts`：纯时间线规则、采样帧校验、碰撞／吸附、手势候选、提交与撤销快照。
- `src/hooks/useAudioEditor.ts`：接收注入的 `AudioEditPort`，管理会话素材、编辑状态、撤销及异步试听／保存，不导入原生 API。
- `src/hooks/useTimelineGesture.ts`：将指针坐标、滚动和缩放转换为时间线手势；取消不修改正式工程。
- `src/components/AudioEditor.tsx`：只依赖编辑视图契约，展示素材库、所选属性和统一时间线。
- `src/components/HistoryRecordMenu.tsx`：独立历史右键菜单，接收记录和操作回调，不调用原生 API。
- `src/components/WorkbenchSidebar.tsx`：默认侧栏的展示与折叠状态；导航行为由使用方传入。
- `src/components/HistoryRecordDialogs.tsx`：独立重命名／删除弹窗，管理表单和确认生命周期。
- `src/components/NoticeMessage.tsx`、`RecordNotifications.tsx`、`SpeechServiceStatus.tsx`：通知及服务状态展示，不承担业务操作。
- `src/components/HistoryDetail.tsx`：只展示记录、通知和播放器，不再管理菜单、表单或弹窗。
- `src/components/SpeechWorkspace.tsx`：配音表单与试听视图；业务状态和操作由使用方传入。
- `src/api/speech.ts`：类型化的原生命令与 Channel 入口。
- `src/api/audioEdit.ts`：`AudioEditPort` 的 Tauri 适配器；由 `AudioWorkbench` 创建并注入控制器，原生命令不进入时间线规则和视图。
- `src/audio/PcmPlayer.ts`：Web Audio 的 PCM 转换、排队、播放时钟、音量与资源释放，不调用模型或保存历史。
- `src/components/RealtimeAudioPlayer.tsx`、`AudioPreview.tsx`：实时和文件播放展示。
- `src/types.ts`：记录、预览、草稿、通知与历史操作的共享数据契约。
- `src-tauri/src/client/mimo/mimo_client.rs`：MiMo 请求构造、鉴权、状态码处理及普通 WAV 响应；由配置模块初始化并注入生成服务。
- `src-tauri/src/client/mimo/model.rs`：MiMo 非流式请求／响应结构，仅在客户端模块内部使用。
- `src-tauri/src/client/mimo/stream.rs`：增量 SSE 解码、音频 Base64 解码、采样对齐与结束校验。
- `src-tauri/src/service/speech/speech_service.rs`：配音流程编排；`generation_task.rs` 管理取消／提交边界、任务生命周期和音频包确认。
- `src-tauri/src/service/audio_edit/audio_edit_service.rs`：导入、试听、保存流程；`edit_session.rs` 管理素材缓存、试听资源和退出清理；`decoder.rs`、`renderer.rs` 分别负责解码／重采样和分块渲染。
- `src-tauri/src/model/speech.rs`、`model/audio_edit.rs`：配音事件与编辑命令的数据契约，保持原序列化字段不变。
- `src-tauri/src/service/history/history_service.rs`：历史规则、异步操作调度、旧记录导入及数据库／文件事务编排；行为测试独立于生产实现存放。
- `src-tauri/src/storage/audio/audio_storage.rs`：受管音频目录、路径校验、旧 WAV 扫描、安全导出及普通音频文件写入。
- `src-tauri/src/storage/audio/pending_speech.rs`、`pending_edit.rs`：临时 WAV 写入／校验、同目录硬链接无覆盖发布与资源释放；不依赖数据库，只有记录插入成功后服务才确认保留文件。
- `src-tauri/src/controller/`：`speech_controller.rs` 适配配音命令与流式通道，`audio_edit_controller.rs` 适配编辑命令与原生导入对话框，`history_controller.rs` 适配两类历史管理与原生导出对话框；命令名、参数和成功返回值不变，失败返回统一的结构化错误。
- `src-tauri/src/lib.rs`：模块声明与薄启动入口；启动和退出装配位于 `config/`。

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

应用数据目录中，`history.sqlite3` 存两类历史元数据，配音 WAV 位于 `audio/`，编辑成品位于 `audio/edits/`；文件独立命名、不覆盖。音频编辑的会话缓存位于 `audio/.editing/`，正常退出时清理，异常退出残留不会导入历史。配音标题为原文规范化后的前 32 个字符，历史中的原文及生成参数属于本地明文数据。

Windows 默认音频目录为 `%APPDATA%\com.audio-workbench.app\audio`。返回给界面与播放器的普通 Windows 路径不带 `\\?\` 前缀；必须使用扩展格式的长路径或特殊路径保留前缀。实际存储目录不变，已有历史无需迁移。

启动时幂等收录已有 WAV，未知原文／音色等字段保持 `null`；缺失文件保留记录并提示。

流式生成先增量写入 `.part`，确认有完整 PCM 和正常结束标记后，补齐 WAV 头并提交历史。正常取消／失败清理本次文件，保留此前音频。硬退出可能留下 `.part`，但它不会作为成功历史导入。

流式文件通过同目录硬链接安全发布，确保不覆盖已有目标，因此音频目录所在文件系统必须支持硬链接（常规 Windows NTFS 应用数据目录支持）。不支持时返回错误并清理本次文件，不降级为覆盖写入。记录插入失败也会清理本次发布的 WAV。

### 原生命令

- `get_tts_status()` → `{ configured: boolean }`
- `generate_speech({ text, voice, style })` → `AudioRecord`，整段生成并保存。
- `generate_speech_stream({ text, voice, style, onAudio, onEvent })` → `AudioRecord`，正常完成后才返回记录。
- `onAudio`：`Channel<ArrayBuffer>`，有序原始 PCM，不传 Base64 或 JSON 数组。
- `onEvent`：`{ taskId, phase }`，阶段为 `requesting`、`streaming`、`saving`；任务先注册，再发送首个事件。
- `acknowledge_speech_audio({ taskId, sequence })`：确认已接受该 PCM 包，序号从 1 开始；每包确认后发送下一包。
- `cancel_speech({ taskId })` → `boolean`，表示是否接受取消；已结束／提交中的任务返回 `false`。取消成功的生成请求以字符串“已取消生成”拒绝。
- `list_speech_history()` / `list_edit_history()` → `AudioRecord[]`，按记录时间从新到旧返回。
- `get_audio_record({ kind, id })` → `AudioRecord`，读取最新元数据和文件存在状态。
- `rename_audio_record({ kind, id, title })` → `AudioRecord`，只更新标题。
- `export_audio_record({ kind, id })` → `string | null`，系统对话框选择后返回实际导出路径；取消返回 `null`。前端不提供任意写入路径。
- `delete_audio_record({ kind, id })` → `void`，删除指定记录与托管文件；文件缺失也可删除记录。
- `import_edit_files()` → `{ sources, errors }`：原生多选，每个文件分别返回结果。
- `import_history_audio({ kind, id })` → `AudioSource`；`release_edit_source({ sourceId })` 释放会话素材。
- `render_edit_preview({ clips })` → `{ previewId, path, clipped }`；`release_edit_preview({ previewId })` 释放试听文件。
- `save_audio_edit({ clips })` → `{ record, clipped }`，保存新成品。

`AudioSource` 包含 `id`、`name`、48kHz 的 `frames` 和最多 2048 个 `peaks`；`EditClip` 包含 `id`、`sourceId`、源内半开区间 `startFrame`／`endFrame`、时间线 `offsetFrame` 和 `gain`。

`AudioRecord` 含 `kind`（`speech` 或 `edit`）、`id`、`title`、`createdAt`（毫秒）、`text`、`model`、`voice`、`style`、`path`、`fileName`、`fileExists`。已保存文件通过 `convertFileSrc(path)` 回听，asset 访问仅允许 `$APPDATA/audio/**`。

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
- `cargo test --manifest-path src-tauri/Cargo.toml --lib`：Windows 下 62 个测试通过，覆盖 SSE／任务、历史分类迁移与隔离、解码／重采样、裁剪／拼接／混音及失败清理。
- `npm run build` 通过，仍有单包超过 500 KB 的体积提示。
- `node --experimental-strip-types --test src/editor/timeline.test.mjs`：20 个纯时间线行为测试通过，覆盖同轨碰撞、跨轨重叠、吸附、裁剪边界、帧精度、取消、过期手势及一次提交／撤销。
- 依赖反转重构后，在隔离的真实桌面实例验证素材导入不自动创建片段、重复拖入、首尾吸附、撞片拒绝、Esc 回滚、跨轨重叠、边缘连续滚动、缩放锚点与一次撤销／重做；0.25–0.75 秒片段试听为 0.5 秒，混合时间线可试听并保存。1200×860 和 760×600 无整页水平溢出；窄窗口素材可直接拖至时间线。
- 界面精简后，真实桌面实例验证卡片浮层与波形候选切换、区域外放下及 Esc 清理、同轨重叠拒绝、右键／Shift+F10 菜单、复制快捷键与撤销、菜单删除、工具栏试听和保存；窄窗口拖动时外层工作区可随边缘持续滚动。
- 新进程不恢复会话素材和片段，但能读取并播放已保存的编辑 WAV；正常关闭验证实例仅清理该实例缓存，保留仍运行实例的缓存。本次未调用收费模型。
- 实际 Windows 桌面流式请求：生成尚未完成时，已收到 3.4 秒、试听 0.4 秒，待播放 2.9 秒。
- 成功流式 WAV 为 24kHz／单声道／16 位，时长 12.32 秒，能从历史回听；末尾播完后没有自动重播。
- 停止试听后仍保存完整记录；收到 PCM 后取消，不增加历史、不残留 `.part`，保留上一段音频。
- 两个配音菜单草稿及预览独立，切换页面停止旧文件播放；760px 视口无横向溢出。
- 实际桌面右键菜单完成重命名与校验、取消删除、系统对话框导出；导出 WAV 与原件字节一致。
- 验证文件移除／还原后的刷新、缺失文件禁用导出、删除存在／缺失文件的记录；已导出副本、本地试听和草稿保持不变。
- 桌面验证仅操作本次创建的两个 WAV，未修改或删除已有用户音频，也未调用收费模型。
- 前端组件重构后验证右键菜单、重命名校验、按记录隔离的通知、删除失败提示、文件恢复、最终删除，以及两页草稿与本地音频保留。未改动后端或调用收费模型。

尚未验证安装包、其他操作系统、所有上游错误状态的真实响应或异常断电恢复。
