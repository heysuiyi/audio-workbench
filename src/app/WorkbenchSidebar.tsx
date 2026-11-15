import { AudioOutlined, PlusOutlined } from "@ant-design/icons";
import { Button, Typography } from "antd";
import type { AudioHistoryController } from "../features/history/hooks/useAudioHistory";
import type { AudioRecordKind, HistoryDialogRequest } from "../features/history/types";
import HistoryList from "../features/history/components/HistoryList";

type WorkbenchSidebarProps = {
  feature: AudioRecordKind;
  disabled: boolean;
  history: AudioHistoryController;
  onNavigate: () => void;
  onSelectRecord: (id: string) => void;
  onRequestDialog: (request: HistoryDialogRequest) => void;
};

function WorkbenchSidebar({
  feature, disabled, history, onNavigate, onSelectRecord, onRequestDialog,
}: WorkbenchSidebarProps) {
  return (
    <aside className="sidebar" aria-label="工作台侧栏">
      <div className="brand">
        <span className="brand-icon"><AudioOutlined /></span>
        <div className="brand-copy">
          <Typography.Title level={4}>Audio Workbench</Typography.Title>
        </div>
      </div>
      <nav className="sidebar-navigation" aria-label={feature === "speech" ? "配音导航" : "音频编辑导航"}>
        <Button
          type="text"
          block
          icon={<PlusOutlined />}
          className={`sidebar-home${history.selectedId === null ? " is-selected" : ""}`}
          aria-current={history.selectedId === null ? "page" : undefined}
          disabled={disabled}
          onClick={onNavigate}
        >
          {feature === "speech" ? "开始配音" : "开始编辑"}
        </Button>
      </nav>
      <HistoryList
          feature={feature}
          history={history}
          disabled={disabled}
          onSelectRecord={onSelectRecord}
          onRequestDialog={onRequestDialog}
      />
    </aside>
  );
}

export default WorkbenchSidebar;
