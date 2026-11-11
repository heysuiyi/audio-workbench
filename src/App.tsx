import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Alert, Button, Card, Form, Input, Typography } from "antd";
import "./App.css";

function App() {
  const [greetMsg, setGreetMsg] = useState("");
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);

  async function greet({ name }: { name: string }) {
    setLoading(true);
    setError("");
    setGreetMsg("");
    try {
      setGreetMsg(await invoke<string>("greet", { name }));
    } catch (error) {
      setError(String(error));
    } finally {
      setLoading(false);
    }
  }

  return (
    <main className="workbench">
      <Typography.Title>Audio Workbench</Typography.Title>
      <Typography.Paragraph type="secondary">
        音频组件实验项目 · Tauri + React + TypeScript
      </Typography.Paragraph>
      <Card title="前后端通信">
        <Typography.Paragraph>
          输入名字，验证 React 与 Rust 的通信。音频功能尚未接入。
        </Typography.Paragraph>
        <Form layout="vertical" onFinish={greet} initialValues={{ name: "" }}>
          <Form.Item label="名字" name="name">
            <Input placeholder="输入名字" />
          </Form.Item>
          <Form.Item>
            <Button type="primary" htmlType="submit" loading={loading}>
              测试通信
            </Button>
          </Form.Item>
        </Form>
        <div aria-live="polite">
          {greetMsg && <Alert type="success" title={greetMsg} showIcon />}
          {error && <Alert type="error" title={error} showIcon />}
        </div>
      </Card>
    </main>
  );
}

export default App;
