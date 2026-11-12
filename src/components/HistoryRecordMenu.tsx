import { cloneElement, type HTMLAttributes, type ReactElement } from "react";
import { DeleteOutlined, DownloadOutlined, EditOutlined, ReloadOutlined } from "@ant-design/icons";
import { Dropdown, type MenuProps } from "antd";
import type { HistoryDialogRequest, SpeechRecord } from "../types";

type HistoryRecordMenuProps = {
  record: SpeechRecord;
  children: ReactElement;
  disabled: boolean;
  busy: boolean;
  statusChecked: boolean;
  onSelect: (id: string) => void;
  onRequestDialog: (request: HistoryDialogRequest) => void;
  onExport: (id: string) => Promise<void>;
  onRefresh: (id: string) => Promise<boolean>;
};

function HistoryRecordMenu({
  record, children, disabled, busy, statusChecked, onSelect, onRequestDialog, onExport, onRefresh,
}: HistoryRecordMenuProps) {
  const unavailable = disabled || busy;
  const menu: MenuProps = {
    items: [
      { key: "rename", label: "重命名", icon: <EditOutlined />, disabled: unavailable },
      {
        key: "export", label: "导出音频", icon: <DownloadOutlined />,
        disabled: unavailable || !statusChecked || !record.fileExists,
      },
      { key: "delete", label: "删除", icon: <DeleteOutlined />, danger: true, disabled: unavailable },
      { type: "divider" },
      { key: "refresh", label: "刷新状态", icon: <ReloadOutlined />, disabled: unavailable },
    ],
    onClick: ({ key }) => {
      if (unavailable) return;
      if (key === "rename" || key === "delete") {
        onRequestDialog({ recordId: record.id, action: key });
      } else if (key === "export" && statusChecked && record.fileExists) {
        void onExport(record.id);
      } else if (key === "refresh") {
        void onRefresh(record.id);
      }
    },
  };
  const trigger = children as ReactElement<HTMLAttributes<HTMLElement>>;

  return (
    <Dropdown
      trigger={["contextMenu"]}
      menu={menu}
      disabled={disabled}
      onOpenChange={(open) => {
        if (open) onSelect(record.id);
      }}
    >
      {cloneElement(trigger, {
        onContextMenu: (event) => {
          event.preventDefault();
          trigger.props.onContextMenu?.(event);
        },
      })}
    </Dropdown>
  );
}

export default HistoryRecordMenu;
