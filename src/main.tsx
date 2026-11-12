import React from "react";
import ReactDOM from "react-dom/client";
import { ConfigProvider } from "antd";
import zhCN from "antd/locale/zh_CN";
import "antd/dist/reset.css";
import AudioWorkbench from "./AudioWorkbench";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <ConfigProvider
      locale={zhCN}
      theme={{
        token: {
          colorPrimary: "#50765d",
          colorLink: "#50765d",
          colorInfo: "#687d65",
          borderRadius: 8,
          colorText: "#303331",
          colorTextSecondary: "#686d69",
          colorBgContainer: "#f2f2f0",
          colorBorder: "transparent",
          fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", "Microsoft YaHei", sans-serif',
        },
        components: {
          Input: {
            activeBg: "#e9ebe7",
            hoverBg: "#ececea",
            activeBorderColor: "transparent",
            hoverBorderColor: "transparent",
            activeShadow: "none",
          },
          Select: {
            activeBorderColor: "transparent",
            hoverBorderColor: "transparent",
            activeOutlineColor: "transparent",
            optionSelectedBg: "#e5ede0",
          },
          Button: { defaultBg: "#e8e9e5", defaultShadow: "none", primaryShadow: "none" },
        },
      }}
    >
      <AudioWorkbench />
    </ConfigProvider>
  </React.StrictMode>,
);
