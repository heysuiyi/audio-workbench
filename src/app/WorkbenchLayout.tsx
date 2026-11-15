import { useState, type ReactNode, type Ref } from "react";
import App from "../shared/components/App";
import { PlaybackDockTarget } from "../shared/audio/PlaybackDock";

type WorkbenchLayoutProps = {
  navigation: ReactNode;
  sidebar: ReactNode;
  header: ReactNode;
  children: ReactNode;
  dialogs: ReactNode;
  mainRef: Ref<HTMLElement>;
};

export default function WorkbenchLayout({ navigation, sidebar, header, children, dialogs, mainRef }: WorkbenchLayoutProps) {
  const [playbackTarget, setPlaybackTarget] = useState<HTMLDivElement | null>(null);
  return <PlaybackDockTarget.Provider value={playbackTarget}><App className="workbench">
    {navigation}
    {sidebar}
    <main ref={mainRef} className="main-content">
      {header && <header className="workbench-header">{header}</header>}
      {children}
      <div className="workbench-playback-host" ref={setPlaybackTarget} />
    </main>
    {dialogs}
  </App></PlaybackDockTarget.Provider>;
}
