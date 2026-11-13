import { Alert, Button, Popover, Tooltip } from "antd";
import { CloseOutlined, LoadingOutlined, OrderedListOutlined, WarningOutlined } from "@ant-design/icons";
import type { SpeechAlignmentSnapshot } from "../types";

type SpeechAlignmentControlProps = {
  snapshot: SpeechAlignmentSnapshot | null;
  loading: boolean;
  pending: boolean;
  onStart: () => void;
  onCancel: () => void;
};

function SpeechAlignmentControl({ snapshot, loading, pending, onStart, onCancel }: SpeechAlignmentControlProps) {
  if (snapshot?.status === "ready") return null;
  const busy = snapshot?.status === "queued" || snapshot?.status === "running";
  if (loading || busy) {
    const label = loading ? "正在检查逐句时间轴" : snapshot?.status === "queued" ? "等待分析，点击取消" : "正在对齐，点击取消";
    return <Tooltip title={label}>
      <Button type="text" className="history-alignment-trigger" aria-label={loading ? label : "取消分析"}
        disabled={loading} loading={pending} onClick={onCancel}
        icon={loading ? <LoadingOutlined /> : <span className="history-alignment-busy"><LoadingOutlined /><CloseOutlined /></span>} />
    </Tooltip>;
  }
  if (snapshot?.status === "failed") {
    return <Popover trigger="click" placement="topRight" title="逐句时间轴分析失败" content={
      <div className="history-alignment-status">
        <Alert type="warning" showIcon title={snapshot.error?.message ?? "时间轴分析失败，请重试。"} />
        {snapshot.error?.code === "configuration" && <div className="history-alignment-setup">
          <p>需安装本地 Python 3.11 / CPU 模型环境。在应用资源目录运行 PowerShell：</p>
          <code>powershell -ExecutionPolicy Bypass -File ".\alignment\setup.ps1" -Home "C:\AudioWorkbenchAlignment"</code>
          <p>使用上述目录时，将 AUDIO_WORKBENCH_ALIGN_HOME 设为 C:\AudioWorkbenchAlignment 后重启应用。
            未设置时使用应用数据目录下的 alignment；环境变量必须为绝对目录。</p>
        </div>}
        <Button size="small" onClick={onStart} loading={pending}>重试</Button>
      </div>
    }>
      <Tooltip title="时间轴分析失败，点击查看详情或重试">
        <Button type="text" className="history-alignment-trigger is-failed" aria-label="时间轴分析失败，查看详情"
          icon={<WarningOutlined />} />
      </Tooltip>
    </Popover>;
  }
  return <Tooltip title="生成逐句时间轴 · 仅在本机分析，不上传音频；首次使用需安装本地环境">
    <Button type="text" className="history-alignment-trigger" aria-label="生成逐句时间轴"
      icon={<OrderedListOutlined />} loading={pending} onClick={onStart} />
  </Tooltip>;
}

export default SpeechAlignmentControl;
