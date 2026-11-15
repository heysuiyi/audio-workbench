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

- **开始配音**：统一文稿编辑入口，顶部“流式生成”开关关闭时生成整段 WAV、保存后手动播放；开启时边生成边试听，正常结束后保存完整 WAV。
- **历史记录**：可折叠列表，点击回听并查看原文、模型、音色、风格和记录时间。

整段与流式生成共用本次会话的一份文稿、音色、风格和音频预览，切换开关不清空内容，也不重新加载文件播放器。生成中禁用模式切换及设置修改。切换历史不改写草稿；文件播放器离开页面时停止播放。默认窗口 1200 × 860，窄视口自动调整布局。

配音工作台固定为顶部设置、居中主体、底部播放栏三段，不再展示“开始配音”或“流式配音”页标题。主体为左侧黑胶唱机和右侧可直接编辑的文稿，按下述统一比例和可用空间缩放；两块内容中心对齐，长文稿在框内滚动。底部播放栏始终预留高度，提示在独立区域内展示，超长时可滚动。两侧不设外层白色卡片或整块绿色底墙。黑胶保留浅绿色底座、唱臂与指示灯，播放时唱片旋转、唱臂落下，暂停或结束时停止；系统开启减少动态效果时不旋转。

顶部采用三段式参数栏：左侧集中模型只读文字与音色选择，中间风格摘要占据剩余宽度，右侧为紧凑的流式生成开关；分组使用留白，不添加外层卡片。风格摘要超长省略，点击向下展开多行编辑，修改即时保存到当前会话草稿，清空后不附加风格指令；点击外部或按 Esc 收起，不挤动主体。当前模型不提供切换入口。输入区使用浅绿色一体式编辑面，正文与字符数在上，底部只保留示例、清空和发送按钮，图标操作提供名称与悬停提示。流式生成时，发送按钮原位切换为取消，不另起取消按钮行；取消中防止重复操作，保存阶段显示加载状态并禁用取消。普通整段生成仍等待完成，不提供未实现的取消能力。窄屏风格独占下一行，正文与唱机在中间层内滚动，底部播放条始终保留。

底部播放条仅展示音频标题、音色、进度和操作控件，不额外展示文件名、保存路径或“音频文件详情”。标题绑定已生成记录，不跟随正在编辑的文稿变化，历史重命名同步更新。成品使用独立受控组件 `src/shared/audio/AudioPlaybackControls.tsx`：通过 `title`、`description` 一并传入音频标题与音色说明，信息渲染及样式由组件自身管理；透明背景、蓝色播放／暂停按钮，音量按钮点击展开静音与音量滑条，当前时间与总时长分列进度条两端；不显示循环、上一段和下一段按钮。组件通过回调连接现有音频元素，不创建第二个播放实例；文件缺失时保留音频信息、隐藏播放控件。流式状态在同一底栏显示真实时长、音量和停止操作，不提供暂停或任意跳转，接收与试听结束后切换成品控制，不重复显示第二套播放器。文件缺失、播放失败及取消相关的必要提示仍然展示。

播放组件采用紧凑左右布局：左侧标题与音色，宽屏中部放置播放操作和进度条，右侧留空；播放按钮为 42×28px，底部播放栏高 72px。仅右侧工作区使用三行 Grid：顶部栏、可滚动内容、底部播放栏；左侧导航与侧栏布局不变。配音与历史详情将控件挂载到工作区底栏，不用固定定位或负边距。窄屏同样保留独立底栏及左侧信息、右侧播放区，长标题省略显示并可通过悬停查看完整标题。

工作区中间层按参考图的 1568×800 内容画布拟合：宽屏下唱机、右侧面板、净间距约为 390∶410∶234，右侧面板宽高为 410∶530。唱机与左列同宽，间距从实际可见边缘计算；两块内容垂直中心对齐，整体居中。

中等宽度优先收紧间距，而不是继续缩小所有面板：宽度方向的缩放单位不低于 0.8px，唱机与正文分别保留 312px、328px；列间距随工作区宽度收紧至 48px，空间充裕时恢复参考比例。高度不足时仍按可用高度缩放。工作区宽度不超过 760px 时改为可滚动单列，断点按工作区而不是整窗计算。

标题、正文、标签、内边距、圆角及操作按钮使用统一缩放规则，并保留可读下限：正文 13–20px、标签 11–15px、普通操作高 28–40px、发送按钮 32–44px；按钮不对宽高做过渡动画。底部播放栏保持 72px，宽屏进度区居中、占约四成宽度；标题与侧栏不随中间内容滚动。

音频编辑可导入本地 WAV、MP3、AAC-LC／ALAC M4A，或从两类历史中导入素材；仅支持单声道和双声道。导入仅加入素材库，拖入时间线才创建片段，同一素材可重复拖入。统一多轨时间线不设“拼接／混音”模式：同轨片段首尾吸附衔接，不允许重叠；跨轨时间重叠即同时播放，空白位置输出静音。拖片段移动或换轨，拖两端裁剪，轨道间隙可新建轨道；Alt 暂停吸附，Esc 取消，方向键调整 10ms、Shift 调整 1s。拖动期间仅显示候选预览，松手一次提交，可撤销／重做；不覆盖或自动推走其他片段。时间线支持缩放和边缘自动滚动，属性面板可输入精确的素材起止、时间线位置及音量。试听和保存使用同一 Rust 渲染器，超限时提示削波，可降低音量后重新保存。

编辑区使用平铺的素材库、属性面板和时间线，减少嵌套边框；历史音频选中即导入。素材拖动先显示跟随指针的卡片，进入时间线后切换为波形落点预览，区域外松手取消；靠近边缘可连续滚动时间线及外层工作区。试听全部和保存集中在时间线工具栏；片段试听、复制和删除放入右键菜单，也可用 Shift+F10 打开，Ctrl／⌘+D 复制、Delete 删除。裁剪手柄在悬停、选中或键盘聚焦时强调。

工程和素材仅保留在当前应用会话，切换功能不会丢失，重启后不恢复。删除时间线片段不会移除素材库中的素材，撤销也无需重新导入；退出编辑器时统一释放会话素材。保存的 48kHz 双声道 16 位 WAV 单独存入编辑历史，可回听、重命名、导出和删除；不会改写源文件或配音历史。网页预览不支持音频编辑。

界面从左侧功能栏到侧栏、右侧工作区使用逐渐变亮的中性灰，音频编辑内部面板进一步提亮；工作区顶部和右侧贴齐窗口，不使用装饰性分隔线。绿色主要用于选中态和操作强调，菜单与历史记录选中底色深于外层背景，悬停时保持选中色。常态仅保留字段、操作和必要状态。输入区关闭过渡与动画，聚焦时仅保留浅灰绿 1px 边框，不显示黑色外轮廓或阴影；选择框与按钮保留内侧 1px 焦点轮廓。错误与取消提示不隐藏。

固定模型为 `mimo-v2.5-tts`，默认音色“苏打”。支持冰糖、茉莉、苏打、白桦、Mia、Chloe、Milo、Dean、mimo_default。默认风格为“用自然、亲切的语气朗读，语速适中。”；清空后不附加风格指令。

配音页的本地导入只用于试听，不上传、不写入历史；替换文件或关闭页面时释放临时 Blob URL。音频编辑中的素材也不上传，只有明确保存的成品写入编辑历史。当前未实现多供应商。

## 历史记录管理

在左侧历史条目上右键，使用应用自己的菜单；右键会选中对应记录，不显示浏览器默认菜单。详情页不放管理按钮。

历史详情沿用开始配音的灰绿唱机与底部播放栏：宽屏左侧唱机、右侧居中原文，窄屏上下排列。原文在独立区域内滚动；已保存的配音 WAV 可手动生成本地逐句时间轴，按真实字符对齐结果高亮、居中和点击跳转，共用同一个播放器，不自动播放。关闭“跟随播放”后仍高亮，但不自动滚动。未对齐句不可跳转，覆盖不足的句子标为“部分对齐”。编辑历史和接收中的 PCM 不参与分析。音色与记录时间显示在标题下，模型及朗读风格收在可展开的“配音信息”中。

播放栏为进度手柄预留左右边距，音量滑条在弹层内保持固定宽度，窄屏下缩小按钮间距与两侧留白。

逐句分析入口位于播放底栏最右侧的列表图标，不占用原文区域；悬停说明本地分析，排队／运行中点击同一位置取消。失败时显示警告图标，点击展开详情、安装指引和重试按钮。窄屏预留独立操作列，不覆盖音量滑条。

播放错误、文件缺失和文件播放器生成状态统一进入页面已有的反馈区，不进入底栏或原文区；底栏只承载标题、进度、播放操作和逐句入口。历史与配音工作台共用 `AudioPreview.notificationTarget` 通知插槽，切换音频时旧提示随播放器卸载／重置，文件缺失仅显示一份提示。已用损坏 WAV 和文件临时移除实测，1200×860／760×600 下错误不增加底栏高度或内部滚动条。

- **重命名**：名称去除首尾空白，允许 1–120 个 Unicode 字符。只改展示标题，不改文件名、原文或生成参数，侧栏同步更新。
- **导出音频**：打开系统保存对话框，复制完整 WAV 字节到选定位置；取消对话框不报错、不生成文件，不改内部记录或源文件。不能导出到应用托管音频目录。
- **删除**：二次确认后永久删除记录和对应托管文件（如存在）。已导出的副本和本地导入文件不受影响；首页草稿保留。
- **刷新状态**：重新检查文件。文件缺失时禁止播放／导出，但仍可重命名和删除记录；还原后刷新即可回听。

选择记录时也会读取最新状态。历史标题旁的刷新图标用于重新读取整个列表。异步操作按记录锁定，过期列表不会覆盖较新的重命名或删除结果。

新配音默认使用原文第一句作为标题；句内空白折叠、末尾句号移除，超过 32 个 Unicode scalar 时显示前 31 个与省略号。完整原文和时间轴不截断；旧标题和手动重命名不变，分析也不会改名。

### 本地逐句分析环境

Python 和模型不随安装包分发。需要 Python 3.11 x64；在 PowerShell 中显式安装（安装会联网下载 CPU 依赖与中英文模型）：

```powershell
.\src-tauri\resources\alignment\setup.ps1 -Home "$env:APPDATA\com.audio-workbench.app\alignment"
npm run tauri dev
```

发布版资源目录下对应入口为 `alignment\setup.ps1`。`AUDIO_WORKBENCH_ALIGN_HOME` 必须为绝对目录；未设置时使用应用数据目录下的 `alignment`。运行目录包含 `venv`、`models/zh`、`models/en`、`nltk`、`manifest.json` 和安装后解析版本的 `requirements.lock`。应用不会从 PATH 选择 Python、自动安装依赖或下载缺失模型。

上面的 Windows 默认目录无需额外设置环境变量。若显式选择其他安装目录，需将 `AUDIO_WORKBENCH_ALIGN_HOME` 指向该绝对目录后启动应用；仅在隔离测试目录准备环境不会自动配置正常应用。安装脚本默认使用 `py -3.11`，也可通过 `-Python "<Python 3.11 x64 可执行文件>"` 指定安装引导解释器；运行时仍仅使用运行目录下的 venv。

打开详情只检查缓存；点击“生成逐句时间轴”才排队分析，全应用最多一个本地 Python 进程。分析不上传音频，无 ASR 或云服务调用。中文和中英混合使用中文模型，纯拉丁字母文本使用英文模型，不承诺其他语言或数字读法的精确覆盖。CPU 对齐是估计，长音频可能耗时或因资源不足失败；失败保留原文与普通回听，可手动重试。

成功时间轴按完整音频、原文、切句版本和模型／依赖清单缓存；重命名不失效，原文／音频／运行清单变化会失效。保留清单时，即使暂时移走解释器，已有有效缓存仍能回听。取消会回收子进程；切换记录不取消用户已启动的分析。删除记录会先等待分析释放文件，再在原删除事务内清理缓存；退出应用也回收分析进程。

删除先在 SQLite 事务中执行 SQL，再删除托管文件并提交；SQL 或文件删除失败时保留可重试的记录。数据库与文件系统不能跨资源保证断电原子性，极端提交失败可能留下文件缺失记录，可再次删除清理。导出通过目标目录内临时文件复制完成后替换，不在复制失败时截断已有目标。

## 流式试听

- 点击“生成并实时试听”后等待首段音频，收到 PCM 后自动播放；首段仍有模型生成延迟。
- 实时区域分别显示生成状态、已接收时长、已试听时长和待播放时长，不使用模拟进度。
- **停止试听**：只停止本次实时播放，后续数据不再排入播放缓冲；请求、完整文件与历史保存继续。
- **取消生成**：流式生成期间点击输入框右下角由发送切换而来的停止图标；终止本地上游请求、立即停止试听，清理本次未提交文件，不写入历史。上游计费仍由平台决定。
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

- `src/app/AudioWorkbench.tsx`：应用装配，组合功能控制器、导航、页面与弹窗；草稿、编辑工程和两个独立历史实例均位于稳定的装配层，不随功能页面卸载。
- `src/app/WorkbenchLayout.tsx`：工作台布局插槽；`FeatureNavigation.tsx` 和 `WorkbenchSidebar.tsx` 负责导航展示，操作通过回调传入。
- `src/app/theme.ts`：Ant Design 主题；`main.tsx` 只挂载应用并配置 Provider。
- `src/features/history/`：公共记录类型、历史 API、记录锁／revision 控制器和记录通知；`HistoryList`、详情、菜单、弹窗就近存放，配音与编辑复用同一套实现但保持独立状态。
- `src/features/speech/`：配音类型、默认参数、原生命令与 Channel、统一草稿 `useSpeechDraft` 及生成控制器、顶部设置、配音表单和实时播放器；不经配音 API 访问历史。
- `src/features/audio-edit/`：编辑契约、原生 API 适配器、纯时间线规则、编辑／手势控制器及拆分后的素材库、属性面板和时间线组件。原生命令仅存在于 `api.ts`，控制器接收注入的 `AudioEditPort`。
- `src/shared/audio/`：通用文件试听、PCM 排队播放和预览类型；不处理生成请求或历史持久化。
- `src/shared/components/`：通用容器 `App` 与通知展示；`shared/types.ts` 只存放真正跨功能的通知类型。
- `src/shared/errors/appError.ts`、`shared/tauri/invoke.ts`：错误码／错误解析和统一原生调用边界，行为测试与错误模块就近存放。
- `src/app/workbench.css`：唯一的工作台样式入口，组合布局、共享音频／控件和各功能样式；布局与功能各自维护响应式规则，保留原有外观和时间线内部滚动。

功能模块内部的 hooks、组件与实现就近组织；跨功能仅依赖公开的数据契约或共享能力，`shared` 不反向依赖功能模块。目录调整不引入全局状态库、前端依赖注入容器或旧路径兼容转发。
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
import App from "./src/shared/components/App";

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

应用数据目录中，`history.sqlite3` 存两类历史元数据及成功的逐句时间轴缓存，配音 WAV 位于 `audio/`，编辑成品位于 `audio/edits/`；文件独立命名、不覆盖。音频编辑的会话缓存位于 `audio/.editing/`，正常退出时清理，异常退出残留不会导入历史。新配音标题取第一句，历史中的原文及生成参数属于本地明文数据。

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
- `get_speech_alignment({ id })` → `SpeechAlignmentSnapshot`，只检查状态和缓存。
- `start_speech_alignment({ id })` → `SpeechAlignmentSnapshot`，手动排队或直接返回有效缓存。
- `cancel_speech_alignment({ id })` → `void`，取消并回收分析进程，不影响普通回听。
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

## 可编辑工程

音频编辑现支持新建、保存、重新打开工程、自动保存及异常退出后的有效快照恢复。素材随工程托管，移动原文件不影响保存的作品；缺失或被篡改的托管素材需重新定位原内容。“保存工程”和“导出音频”分别保存可编辑状态与 WAV 成品。使用说明、数据位置、恢复边界与验证命令见 [工程保存与恢复](docs/edit-projects.md)。

## 已验证

- 新标题与共享切句：`cargo test --manifest-path src-tauri/Cargo.toml --lib service::history::` 31 项通过。缓存／并发／取消／删除回滚的 alignment 测试 18 项、逐句区间 node:test 3 项、Python worker 测试 9 项通过；最终前端构建通过，仅保留包体积提示。
- 本地环境已在隔离目录实际安装：Python 3.11.9 x64、WhisperX 3.8.6、torch／torchaudio 2.8.0+cpu、torchvision 0.23.0+cpu、transformers 4.57.6、scipy 1.16.3、NLTK 3.9.2。中英文固定 revision 模型与英文 tokenizer 实际离线加载成功，完整解析版本写入运行目录 `requirements.lock`。NLTK 固定为 3.9.2，避免本次网络环境下 3.10.4 下载器拒绝代理解析地址而无法准备资源。
- WhisperX 3.8.6 原始字符时间会把 CTC blank 尾帧并入前字，真实测试发现会吞掉句间静音。经确认改用 `ctc_alignment.py` 的本地发射帧适配器：沿用同一模型及 trellis 路径，仅保留实际字符发射帧，不使用 VAD、均分或推算边界。算法版本为 `sentence-alignment-v2-emission-frames`，旧版本缓存失效。[上游实现](https://github.com/m-bain/whisperX/blob/v3.8.6/whisperx/alignment.py)。
- 使用 Windows System.Speech 中文／英文语音生成真实夹具，清除其自带静音尾部后插入精确 1 秒间隔：完整中文句界最大误差 0.355 秒，英文 0.184 秒，间隔中不高亮；中英混合和数字覆盖不足时标记部分对齐。309.458 秒音频实际分析成功，返回完整 69 句，末句时间超过 308 秒，无前半段截断。未使用收费模型。
- 隔离真实桌面实例验证手动生成、暂停点击句子真实改变 `audio.currentTime` 且不强行播放、播放高亮、内部滚动居中、关闭跟随后仅高亮、自然结束保留末句、重播及向后拖动。1200×860／760×600 无横向溢出，长标题底栏单行省略，逐句区上下渐隐且标题不进入滚动区。
- 实测排队／运行取消、分析中切换记录响应隔离、运行中删除并清理 WAV／缓存、窗口关闭回收真实 Python。重启后移走解释器仍加载 69 句缓存并跳转到 269.256 秒；缺解释器／模型时新分析显示安全安装错误，环境还原后手动重试成功。分析进程强制 HF 离线环境。所有记录操作仅使用独立测试 identifier，未修改用户原有历史。

- 重构后真实整段生成、保存和历史回听正常。
- `cargo test --manifest-path src-tauri/Cargo.toml --lib`：Windows 下 62 个测试通过，覆盖 SSE／任务、历史分类迁移与隔离、解码／重采样、裁剪／拼接／混音及失败清理。
- `npm run build` 通过，仍有单包超过 500 KB 的体积提示。
- `node --experimental-strip-types --test src/features/audio-edit/timeline.test.mjs src/shared/errors/appError.test.mjs`：纯时间线与错误处理行为测试，覆盖同轨碰撞、跨轨重叠、吸附、裁剪边界、帧精度、取消、过期手势、一次提交／撤销及错误码判定。
- 前端功能模块整理后，1200×860／760×600 的配音与编辑四种布局状态与整理前的尺寸、间距及背景计算结果一致，均无整页横向溢出；隔离桌面实例验证配音草稿与编辑工程跨功能保留、原生导入、拖入候选提交、精确裁剪、复制／撤销／重做、0.5 秒试听及成品保存／重命名／删除，未调用模型。
- 依赖反转重构后，在隔离的真实桌面实例验证素材导入不自动创建片段、重复拖入、首尾吸附、撞片拒绝、Esc 回滚、跨轨重叠、边缘连续滚动、缩放锚点与一次撤销／重做；0.25–0.75 秒片段试听为 0.5 秒，混合时间线可试听并保存。1200×860 和 760×600 无整页水平溢出；窄窗口素材可直接拖至时间线。
- 界面精简后，真实桌面实例验证卡片浮层与波形候选切换、区域外放下及 Esc 清理、同轨重叠拒绝、右键／Shift+F10 菜单、复制快捷键与撤销、菜单删除、工具栏试听和保存；窄窗口拖动时外层工作区可随边缘持续滚动。
- 原编辑会话版本仅保留成品 WAV；新增工程持久化后可在新进程通过工程选择器恢复素材和片段。正常关闭仍仅清理该实例缓存，工程托管素材独立保留。
- 实际 Windows 桌面流式请求：生成尚未完成时，已收到 3.4 秒、试听 0.4 秒，待播放 2.9 秒。
- 成功流式 WAV 为 24kHz／单声道／16 位，时长 12.32 秒，能从历史回听；末尾播完后没有自动重播。
- 停止试听后仍保存完整记录；收到 PCM 后取消，不增加历史、不残留 `.part`，保留上一段音频。
- 统一配音入口后，浏览器验证顶部音色、风格与模式切换，文稿与设置跨模式保留；生成中设置与开关禁用。375px／1200px 视口无页面溢出，TypeScript 检查通过；未调用收费模型。
- 实际桌面右键菜单完成重命名与校验、取消删除、系统对话框导出；导出 WAV 与原件字节一致。
- 验证文件移除／还原后的刷新、缺失文件禁用导出、删除存在／缺失文件的记录；已导出副本、本地试听和草稿保持不变。
- 桌面验证仅操作本次创建的两个 WAV，未修改或删除已有用户音频，也未调用收费模型。
- 前端组件重构后验证右键菜单、重命名校验、按记录隔离的通知、删除失败提示、文件恢复、最终删除，以及两页草稿与本地音频保留。未改动后端或调用收费模型。

尚未验证安装包、其他操作系统、所有上游错误状态的真实响应或异常断电恢复。
