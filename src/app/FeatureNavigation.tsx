import { ScissorOutlined, SoundOutlined } from "@ant-design/icons";
import type { AudioRecordKind } from "../features/history/types";

type FeatureNavigationProps = {
  feature: AudioRecordKind;
  disabled: boolean;
  onSelect: (feature: AudioRecordKind) => void;
};

export default function FeatureNavigation({ feature, disabled, onSelect }: FeatureNavigationProps) {
  return <nav className="feature-rail" aria-label="功能导航">
    <button
      type="button"
      className={`feature-rail-item${feature === "speech" ? " is-selected" : ""}`}
      aria-label="文生音"
      aria-current={feature === "speech" ? "page" : undefined}
      title="文生音"
      disabled={disabled}
      onClick={() => onSelect("speech")}
    >
      <SoundOutlined aria-hidden="true" />
    </button>
    <button
      type="button"
      className={`feature-rail-item${feature === "edit" ? " is-selected" : ""}`}
      aria-label="音频编辑"
      aria-current={feature === "edit" ? "page" : undefined}
      title="音频编辑"
      disabled={disabled}
      onClick={() => onSelect("edit")}
    >
      <ScissorOutlined aria-hidden="true" />
    </button>
  </nav>;
}
