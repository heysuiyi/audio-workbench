import type { Notice } from "../../../shared/types";
import NoticeMessage from "../../../shared/components/NoticeMessage";

type RecordNotificationsProps = {
  notice?: Notice;
};

function RecordNotifications({ notice }: RecordNotificationsProps) {
  if (!notice) return null;

  return (
    <div className="history-detail-notices">
      <NoticeMessage notice={notice} />
    </div>
  );
}

export default RecordNotifications;
