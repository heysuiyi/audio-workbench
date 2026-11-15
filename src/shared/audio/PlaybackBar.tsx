import type { ReactNode } from "react";
import "./playback-bar.css";

type PlaybackBarProps = {
  title: string;
  description?: string;
  children: ReactNode;
  actions?: ReactNode;
};

export default function PlaybackBar({ title, description, children, actions }: PlaybackBarProps) {
  return <section className="playback-bar" aria-label="音频播放器">
    <div className="playback-bar-info">
      <strong className="audio-playback-title" title={title}>{title}</strong>
      {description && <span className="audio-playback-description">{description}</span>}
    </div>
    <div className="playback-bar-center">{children}</div>
    <div className="playback-bar-actions">{actions}</div>
  </section>;
}
