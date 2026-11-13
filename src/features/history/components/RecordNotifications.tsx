import { Typography } from "antd";
import type { Notice } from "../../../shared/types";
import NoticeMessage from "../../../shared/components/NoticeMessage";

type RecordNotificationsProps = {
  fileExists: boolean;
  notice?: Notice;
};

function RecordNotifications({ fileExists, notice }: RecordNotificationsProps) {
  if (fileExists && !notice) return null;

  return (
    <div className="history-detail-notices">
      {!fileExists && (
        <Typography.Text type="secondary">文件缺失，可右键重命名、删除或刷新状态。</Typography.Text>
      )}
      <NoticeMessage notice={notice} />
    </div>
  );
}

export default RecordNotifications;
