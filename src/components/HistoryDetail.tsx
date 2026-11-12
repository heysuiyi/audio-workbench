import { useEffect, useRef, useState } from "react";
import { Alert, Form, Input, Modal, Spin, Typography } from "antd";
import { convertFileSrc } from "@tauri-apps/api/core";
import AudioPreview from "./AudioPreview";
import type { SpeechRecord } from "../types";

export type HistoryAction = "refresh" | "rename" | "export" | "delete";
export type HistoryNotice = { type: "success" | "error"; message: string };
export type HistoryDialogRequest = { recordId: string; action: "rename" | "delete" };

type HistoryDetailProps = {
  record: SpeechRecord;
  action?: HistoryAction;
  notice?: HistoryNotice;
  statusChecked: boolean;
  dialogRequest?: HistoryDialogRequest;
  onRename: (id: string, title: string) => Promise<boolean>;
  onDelete: (record: SpeechRecord) => Promise<boolean>;
};

function HistoryDetail({
  record, action, notice, statusChecked, dialogRequest, onRename, onDelete,
}: HistoryDetailProps) {
  const [renameOpen, setRenameOpen] = useState(false);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [renameAttempted, setRenameAttempted] = useState(false);
  const [deleteAttempted, setDeleteAttempted] = useState(false);
  const submissionPending = useRef(false);
  const [renameForm] = Form.useForm<{ title: string }>();
  const busy = action !== undefined;

  useEffect(() => {
    if (!dialogRequest || dialogRequest.recordId !== record.id) return;
    if (dialogRequest.action === "rename") {
      renameForm.setFieldsValue({ title: record.title });
      setRenameAttempted(false);
      setDeleteOpen(false);
      setRenameOpen(true);
    } else {
      setDeleteAttempted(false);
      setRenameOpen(false);
      setDeleteOpen(true);
    }
  }, [dialogRequest, record.id, renameForm]);

  async function submitRename({ title }: { title: string }) {
    if (submissionPending.current || busy) return;
    submissionPending.current = true;
    setRenameAttempted(true);
    try {
      if (await onRename(record.id, title.trim())) setRenameOpen(false);
    } finally {
      submissionPending.current = false;
    }
  }

  async function confirmDelete() {
    if (submissionPending.current || busy) return;
    submissionPending.current = true;
    setDeleteAttempted(true);
    try {
      if (await onDelete(record)) setDeleteOpen(false);
    } finally {
      submissionPending.current = false;
    }
  }

  const recordedAt = new Date(record.createdAt).toLocaleString("zh-CN", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  });

  return (
    <article className="history-detail" aria-labelledby="history-record-title">
      <header className="history-detail-header">
        <Typography.Title level={3} id="history-record-title">{record.title}</Typography.Title>
        <Typography.Text type="secondary">
          记录时间 · <time dateTime={new Date(record.createdAt).toISOString()}>{recordedAt}</time>
        </Typography.Text>
      </header>
      {(!record.fileExists || notice) && (
        <div className="history-detail-notices">
          {!record.fileExists && (
            <Typography.Text type="secondary">文件缺失，可右键重命名、删除或刷新状态。</Typography.Text>
          )}
          {notice && (
            <Alert
              type={notice.type}
              showIcon
              title={notice.type === "error" ? "操作未完成" : "操作成功"}
              description={notice.message}
              role={notice.type === "error" ? "alert" : "status"}
            />
          )}
        </div>
      )}
      <div className="history-detail-grid">
        <section className="history-metadata-panel" aria-labelledby="record-metadata-title">
          <Typography.Title level={4} id="record-metadata-title">配音信息</Typography.Title>
          <dl className="record-metadata">
            <div>
              <dt>音色</dt>
              <dd>{record.voice ?? "未记录"}</dd>
            </div>
            <div>
              <dt>生成模型</dt>
              <dd>{record.model ?? "未记录"}</dd>
            </div>
            <div className="record-style">
              <dt>朗读风格</dt>
              <dd>{record.style === null ? "未记录" : record.style || "未指定"}</dd>
            </div>
          </dl>
          <div className="record-original">
            <Typography.Title level={4}>原始文本</Typography.Title>
            {record.text === null ? (
              <Typography.Paragraph type="secondary">未记录原文</Typography.Paragraph>
            ) : (
              <Typography.Paragraph className="history-original-text">{record.text}</Typography.Paragraph>
            )}
          </div>
        </section>
        <section className="preview-panel history-audio-panel" aria-labelledby="history-player-title">
          <Typography.Title level={4} id="history-player-title">音频回听</Typography.Title>
          {statusChecked ? (
            <AudioPreview
              key={`${record.id}:${record.path}:${record.fileExists}`}
              audio={{
                kind: "saved",
                fileName: record.fileName,
                path: record.path,
                fileExists: record.fileExists,
                url: record.fileExists ? convertFileSrc(record.path) : "",
              }}
            />
          ) : (
            <div className="history-status-check" role="status">
              {action === "refresh" && <Spin size="small" />}
              <Typography.Text type="secondary">
                {action === "refresh" ? "正在检查音频文件…" : "请刷新状态后播放或导出音频。"}
              </Typography.Text>
            </div>
          )}
        </section>
      </div>
      <Modal
        title="重命名历史记录"
        open={renameOpen}
        okText="保存"
        cancelText="取消"
        confirmLoading={action === "rename"}
        okButtonProps={{ disabled: busy && action !== "rename" }}
        cancelButtonProps={{ disabled: busy }}
        closable={!busy}
        maskClosable={!busy}
        keyboard={!busy}
        onOk={() => renameForm.submit()}
        onCancel={() => {
          if (!submissionPending.current && !busy) setRenameOpen(false);
        }}
      >
        <Form form={renameForm} layout="vertical" onFinish={submitRename}>
          <Form.Item
            name="title"
            label="记录名称"
            extra="名称会去除首尾空白，需为 1–120 个 Unicode 字符；不会修改音频文件名或原始文本。"
            rules={[{
              validator: (_, value: string | undefined) => {
                const length = Array.from((value ?? "").trim()).length;
                return length >= 1 && length <= 120
                  ? Promise.resolve()
                  : Promise.reject(new Error("请输入 1–120 个字符的名称（不含首尾空白）。"));
              },
            }]}
          >
            <Input
              autoFocus
              disabled={busy}
              showCount={{ formatter: ({ value }) => `${Array.from(value.trim()).length} / 120` }}
              onPressEnter={(event) => {
                event.preventDefault();
                renameForm.submit();
              }}
            />
          </Form.Item>
        </Form>
        {renameAttempted && notice?.type === "error" && (
          <Alert type="error" showIcon title="重命名失败" description={notice.message} role="alert" />
        )}
      </Modal>
      <Modal
        title="永久删除历史记录？"
        open={deleteOpen}
        okText="永久删除"
        cancelText="取消"
        confirmLoading={action === "delete"}
        okButtonProps={{ danger: true, disabled: busy && action !== "delete" }}
        cancelButtonProps={{ disabled: busy }}
        closable={!busy}
        maskClosable={!busy}
        keyboard={!busy}
        onOk={() => { void confirmDelete(); }}
        onCancel={() => {
          if (!submissionPending.current && !busy) setDeleteOpen(false);
        }}
      >
        <Typography.Paragraph strong>{record.title}</Typography.Paragraph>
        <Typography.Paragraph>
          将永久删除这条历史记录及其对应的应用管理音频文件（如果文件仍存在）。此操作无法撤销，不会删除已导出的副本，也不会删除本地导入的文件。
        </Typography.Paragraph>
        {deleteAttempted && notice?.type === "error" && (
          <Alert type="error" showIcon title="删除失败" description={notice.message} role="alert" />
        )}
      </Modal>
    </article>
  );
}

export default HistoryDetail;
