import type { ReactNode, Ref } from "react";
import App from "../shared/components/App";

type WorkbenchLayoutProps = {
  navigation: ReactNode;
  sidebar: ReactNode;
  header: ReactNode;
  children: ReactNode;
  dialogs: ReactNode;
  mainRef: Ref<HTMLElement>;
};

export default function WorkbenchLayout({ navigation, sidebar, header, children, dialogs, mainRef }: WorkbenchLayoutProps) {
  return <App className="workbench">
    {navigation}
    {sidebar}
    <main ref={mainRef} className="main-content">
      <header className="workbench-header">{header}</header>
      {children}
    </main>
    {dialogs}
  </App>;
}
