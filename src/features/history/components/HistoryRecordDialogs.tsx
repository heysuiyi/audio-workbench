import { useEffect, useRef, useState } from "react";
import { Form, Input, Modal, Typography } from "antd";
import type { HistoryAction, HistoryDialogRequest, AudioRecord } from "../types";
import type { Notice } from "../../../shared/types";
import NoticeMessage from "../../../shared/components/NoticeMessage";

type HistoryRecordDialogsProps = {
  record: AudioRecord | undefined;
  request: HistoryDialogRequest | null;
  action: HistoryAction | undefined;
  notice: Notice | undefined;
  onClose: () => void;
  onRename: (id: string, title: string) => Promise<boolean>;
  onDelete: (record: AudioRecord) => Promise<boolean>;
};

type DialogSnapshot = { request: HistoryDialogRequest; record: AudioRecord };

function HistoryRecordDialogs({
  record, request, action, notice, onClose, onRename, onDelete,
}: HistoryRecordDialogsProps) {
  const [renameForm] = Form.useForm<{ title: string }>();
  const [snapshot, setSnapshot] = useState<DialogSnapshot | null>(null);
  const [attempted, setAttempted] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const submissionPending = useRef<HistoryDialogRequest | null>(null);
  const currentRequest = useRef(request);
  const currentRecord = useRef(record);
  currentRecord.current = record;
  currentRequest.current = request;
  const recordId = record?.id;
  const busy = action !== undefined || submitting;
  const dialogRecord = record?.id === request?.recordId
    ? record
    : snapshot?.request === request ? snapshot?.record : undefined;

  useEffect(() => {
    if (!request) {
      setSnapshot(null);
      setAttempted(false);
      return;
    }
    const record = currentRecord.current;
    if (!record || record.id !== request.recordId) return;
    setSnapshot({ request, record });
    setAttempted(false);
    if (request.action === "rename") {
      // Start a new editing session without overwriting input on later title updates.
      renameForm.resetFields();
      renameForm.setFieldsValue({ title: record.title });
    }
  }, [request, recordId, renameForm]);

  function close() {
    if (!submissionPending.current && !busy) onClose();
  }

  async function submitRename({ title }: { title: string }) {
    if (!request || request.action !== "rename" || !dialogRecord || submissionPending.current || busy) return;
    const submittedRequest = request;
    submissionPending.current = submittedRequest;
    setSubmitting(true);
    setAttempted(true);
    try {
      if (await onRename(dialogRecord.id, title.trim()) && currentRequest.current === submittedRequest) onClose();
    } finally {
      submissionPending.current = null;
      setSubmitting(false);
    }
  }

  async function confirmDelete() {
    if (!request || request.action !== "delete" || !dialogRecord || submissionPending.current || busy) return;
    const submittedRequest = request;
    submissionPending.current = submittedRequest;
    setSubmitting(true);
    setAttempted(true);
    try {
      if (await onDelete(dialogRecord) && currentRequest.current === submittedRequest) onClose();
    } finally {
      submissionPending.current = null;
      setSubmitting(false);
    }
  }

  return (
    <>
      <Modal
        title="重命名历史记录"
        open={Boolean(dialogRecord && request?.action === "rename")}
        okText="保存"
        cancelText="取消"
        confirmLoading={action === "rename" || (submitting && request?.action === "rename")}
        okButtonProps={{ disabled: busy && action !== "rename" && !submitting }}
        cancelButtonProps={{ disabled: busy }}
        closable={!busy}
        maskClosable={!busy}
        keyboard={!busy}
        onOk={() => renameForm.submit()}
        onCancel={close}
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
        <NoticeMessage notice={attempted && notice?.type === "error" ? notice : undefined} errorTitle="重命名失败" />
      </Modal>
      <Modal
        title="永久删除历史记录？"
        open={Boolean(dialogRecord && request?.action === "delete")}
        okText="永久删除"
        cancelText="取消"
        confirmLoading={action === "delete" || (submitting && request?.action === "delete")}
        okButtonProps={{ danger: true, disabled: busy && action !== "delete" && !submitting }}
        cancelButtonProps={{ disabled: busy }}
        closable={!busy}
        maskClosable={!busy}
        keyboard={!busy}
        onOk={() => { void confirmDelete(); }}
        onCancel={close}
      >
        <Typography.Paragraph strong>{dialogRecord?.title}</Typography.Paragraph>
        <Typography.Paragraph>
          将永久删除这条历史记录及其对应的应用管理音频文件（如果文件仍存在）。此操作无法撤销，不会删除已导出的副本，也不会删除本地导入的文件。
        </Typography.Paragraph>
        <NoticeMessage notice={attempted && notice?.type === "error" ? notice : undefined} errorTitle="删除失败" />
      </Modal>
    </>
  );
}

export default HistoryRecordDialogs;
