import { useState } from "react";
import { AudioOutlined, DownOutlined, FileTextOutlined, HistoryOutlined, PlusOutlined, ReloadOutlined } from "@ant-design/icons";
import { Button, Spin, Typography } from "antd";
import type { SpeechGenerationMode } from "../api/speech";
import type { AudioHistoryController } from "../hooks/useAudioHistory";
import type { AudioRecordKind, HistoryDialogRequest } from "../types";
import HistoryRecordMenu from "./HistoryRecordMenu";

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
  const [historyExpanded, setHistoryExpanded] = useState(true);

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
        <div className="history-group">
          <div className="history-group-heading">
            <Button
              type="text"
              block
              icon={<HistoryOutlined />}
              className="history-toggle"
              aria-expanded={historyExpanded}
              aria-controls={`${feature}-history-list`}
              disabled={disabled}
              onClick={() => setHistoryExpanded((expanded) => !expanded)}
            >
              <span className="sidebar-label">{feature === "speech" ? "历史记录" : "编辑历史"}</span>
              <DownOutlined className={`history-chevron${historyExpanded ? " is-expanded" : ""}`} />
            </Button>
            <Button
              type="text"
              size="small"
              icon={<ReloadOutlined />}
              className="history-refresh"
              aria-label="刷新历史记录"
              title="刷新历史记录"
              loading={history.state === "loading"}
              disabled={disabled || history.state === "browser" || history.state === "loading"}
              onClick={history.reload}
            />
          </div>
          <div id={`${feature}-history-list`} className="history-list" hidden={!historyExpanded}>
            {history.state === "loading" && (
              <div className="sidebar-status" role="status">
                <Spin size="small" />
                <span>读取中…</span>
              </div>
            )}
            {history.state === "browser" && (
              <p className="sidebar-message">桌面应用中可查看历史</p>
            )}
            {history.state === "error" && (
              <div className="sidebar-message sidebar-error" role="alert">
                <strong>无法读取历史记录</strong>
                <p>{history.error}</p>
                <Button size="small" disabled={disabled} onClick={history.reload}>重试</Button>
              </div>
            )}
            {history.state === "ready" && history.records.length === 0 && (
              <p className="sidebar-message">暂无记录</p>
            )}
            {history.records.length > 0 && (
              <ul className="history-items">
                {history.records.map((record) => (
                  <li key={record.id}>
                    <HistoryRecordMenu
                      record={record}
                      disabled={disabled}
                      busy={history.actions[record.id] !== undefined}
                      statusChecked={history.checkedRecordId === record.id}
                      onSelect={onSelectRecord}
                      onRequestDialog={onRequestDialog}
                      onExport={history.exportRecord}
                      onRefresh={history.refreshRecord}
                    >
                      <button
                        type="button"
                        className={`history-item${history.selectedId === record.id ? " is-selected" : ""}`}
                        title={record.title}
                        aria-current={history.selectedId === record.id ? "page" : undefined}
                        aria-haspopup="menu"
                        disabled={disabled}
                        onClick={() => onSelectRecord(record.id)}
                      >
                        <FileTextOutlined aria-hidden="true" />
                        <span>{record.title}</span>
                      </button>
                    </HistoryRecordMenu>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      </nav>
    </aside>
  );
}

export default WorkbenchSidebar;
