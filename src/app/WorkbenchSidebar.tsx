import { AudioOutlined, PlusOutlined } from "@ant-design/icons";
import { Button, Typography } from "antd";
import type { SpeechGenerationMode } from "../features/speech/types";
import type { AudioHistoryController } from "../features/history/hooks/useAudioHistory";
import type { AudioRecordKind, HistoryDialogRequest } from "../features/history/types";
import HistoryList from "../features/history/components/HistoryList";

type WorkbenchSidebarProps = {
  feature: AudioRecordKind;
  mode: SpeechGenerationMode;
  disabled: boolean;
  history: AudioHistoryController;
  onNavigate: (mode: SpeechGenerationMode) => void;
  onSelectRecord: (id: string) => void;
  onRequestDialog: (request: HistoryDialogRequest) => void;
};

function WorkbenchSidebar({
  feature, mode, disabled, history, onNavigate, onSelectRecord, onRequestDialog,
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
          className={`sidebar-home${history.selectedId === null && (feature === "edit" || mode === "batch") ? " is-selected" : ""}`}
          aria-current={history.selectedId === null && (feature === "edit" || mode === "batch") ? "page" : undefined}
          disabled={disabled}
          onClick={() => onNavigate("batch")}
        >
          {feature === "speech" ? "开始配音" : "开始编辑"}
        </Button>
        {feature === "speech" && <Button
          type="text"
          block
          icon={<AudioOutlined />}
          className={`sidebar-home${history.selectedId === null && mode === "stream" ? " is-selected" : ""}`}
          aria-current={history.selectedId === null && mode === "stream" ? "page" : undefined}
          disabled={disabled}
          onClick={() => onNavigate("stream")}
        >
          流式配音
        </Button>}
        <HistoryList
          feature={feature}
          history={history}
          disabled={disabled}
          onSelectRecord={onSelectRecord}
          onRequestDialog={onRequestDialog}
        />
      </nav>
    </aside>
  );
}

export default WorkbenchSidebar;
