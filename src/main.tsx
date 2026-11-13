import React from "react";
import ReactDOM from "react-dom/client";
import { ConfigProvider } from "antd";
import zhCN from "antd/locale/zh_CN";
import "antd/dist/reset.css";
import AudioWorkbench from "./app/AudioWorkbench";
import { workbenchTheme } from "./app/theme";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <ConfigProvider
      locale={zhCN}
      theme={workbenchTheme}
    >
      <AudioWorkbench />
    </ConfigProvider>
  </React.StrictMode>,
);
