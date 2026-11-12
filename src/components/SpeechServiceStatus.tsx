import { Alert, Typography } from "antd";
import type { SpeechConfiguration } from "../hooks/useSpeechGeneration";

interface SpeechServiceStatusProps {
  configuration: SpeechConfiguration;
}

function SpeechServiceStatus({ configuration }: SpeechServiceStatusProps) {
  return (
    <div className="generation-status" aria-live="polite">
      {configuration === "checking" && <Typography.Text type="secondary">检查语音服务…</Typography.Text>}
      {configuration === "missing" && (
        <Alert type="warning" showIcon title="未配置 MiMo 凭据" description="设置 MIMO_API_KEY 用户环境变量后重启应用。" />
      )}
      {configuration === "browser" && (
        <Typography.Text type="secondary" className="environment-note">浏览器仅支持本地试听，生成请使用桌面应用。</Typography.Text>
      )}
      {configuration === "error" && (
        <Alert type="error" showIcon title="无法检查语音服务配置" description="请关闭并重新打开桌面应用后再试。" />
      )}
    </div>
  );
}

export default SpeechServiceStatus;
