import { useEffect, useRef, useState } from "react";
import { Checkbox } from "antd";
import type { SpeechAlignmentSegment } from "../types";

type SentenceTranscriptProps = {
  segments: SpeechAlignmentSegment[];
  activeIndex: number;
  onSeek: (seconds: number) => void;
};

function SentenceTranscript({ segments, activeIndex, onSeek }: SentenceTranscriptProps) {
  const [follow, setFollow] = useState(true);
  const scrollRef = useRef<HTMLDivElement>(null);
  const previousIndex = useRef(-1);

  useEffect(() => {
    const changed = previousIndex.current !== activeIndex;
    previousIndex.current = activeIndex;
    if (!changed || !follow || activeIndex < 0) return;
    const container = scrollRef.current;
    const sentence = container?.querySelector<HTMLElement>(`[data-sentence-index="${activeIndex}"]`);
    if (!container || !sentence) return;
    const top = container.scrollTop + sentence.getBoundingClientRect().top
      - container.getBoundingClientRect().top - (container.clientHeight - sentence.clientHeight) / 2;
    container.scrollTo({
      top: Math.max(0, Math.min(top, container.scrollHeight - container.clientHeight)),
      behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "instant" : "smooth",
    });
  }, [activeIndex, follow]);

  return (
    <>
      <div className="history-sentence-toolbar">
        <Checkbox checked={follow} onChange={(event) => setFollow(event.target.checked)}>跟随播放</Checkbox>
        <span>点击句子跳转，不改变播放或暂停状态</span>
      </div>
      <div className="history-original-scroll history-sentence-scroll" ref={scrollRef} tabIndex={0} aria-label="逐句原文">
        <ol className="history-sentences">
          {segments.map((segment, index) => {
            const aligned = segment.start !== null && segment.end !== null;
            const active = index === activeIndex;
            return (
              <li key={index} data-sentence-index={index} className={`history-sentence${active ? " is-active" : ""}`}>
                {aligned ? (
                  <button type="button" className="history-sentence-text" aria-current={active ? "true" : undefined}
                    onClick={() => onSeek(segment.start!)}>
                    {segment.text}
                    {segment.partial && <span className="history-sentence-quality">部分对齐</span>}
                  </button>
                ) : (
                  <span className="history-sentence-text is-unaligned">
                    {segment.text}
                    <span className="history-sentence-quality" title="没有可靠的字符时间，无法跳转">未对齐 · 无可靠时间</span>
                  </span>
                )}
              </li>
            );
          })}
        </ol>
      </div>
    </>
  );
}

export default SentenceTranscript;
