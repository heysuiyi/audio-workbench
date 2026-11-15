import { useEffect, useRef } from "react";
import type { SpeechAlignmentSegment } from "../types";

type SentenceTranscriptProps = {
  segments: SpeechAlignmentSegment[];
  activeIndex: number;
  onSeek: (seconds: number) => void;
  follow: boolean;
};

function SentenceTranscript({ segments, activeIndex, onSeek, follow }: SentenceTranscriptProps) {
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
                  </button>
                ) : (
                  <span className="history-sentence-text is-unaligned">
                    {segment.text}
                  </span>
                )}
              </li>
            );
          })}
        </ol>
      </div>
  );
}

export default SentenceTranscript;
