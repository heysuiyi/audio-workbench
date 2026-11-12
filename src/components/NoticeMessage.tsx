import { Alert } from "antd";
import type { Notice } from "../types";

type NoticeMessageProps = {
  notice?: Notice;
  errorTitle?: string;
  successTitle?: string;
  className?: string;
};

function NoticeMessage({
  notice, errorTitle = "操作未完成", successTitle = "操作成功", className,
}: NoticeMessageProps) {
  if (!notice) return null;

  return (
    <Alert
      className={className}
      type={notice.type}
      showIcon
      title={notice.type === "error" ? errorTitle : successTitle}
      description={notice.message}
      role={notice.type === "error" ? "alert" : "status"}
    />
  );
}

export default NoticeMessage;
