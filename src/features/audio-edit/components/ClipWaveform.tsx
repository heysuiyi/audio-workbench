import { useMemo } from "react";
import type { AudioSource, TimelineClip } from "../types";

function ClipWaveform({ source, clip }: { source: AudioSource; clip: TimelineClip }) {
  const path = useMemo(() => {
    const first = Math.floor(clip.startFrame / source.frames * source.peaks.length);
    const last = Math.min(source.peaks.length, Math.ceil(clip.endFrame / source.frames * source.peaks.length));
    const count = Math.max(1, last - first);
    const stride = Math.max(1, Math.ceil(count / 512));
    const commands: string[] = [];
    for (let index = first; index < last; index += stride) {
      let peak = 0;
      for (let sample = index; sample < Math.min(index + stride, last); sample++) peak = Math.max(peak, source.peaks[sample]);
      const x = (index - first + stride / 2) / count * 1000;
      const height = Math.max(1, peak * 43);
      commands.push(`M${x.toFixed(1)} ${(50 - height).toFixed(1)}V${(50 + height).toFixed(1)}`);
    }
    return commands.join("");
  }, [source, clip.startFrame, clip.endFrame]);
  return <svg viewBox="0 0 1000 100" preserveAspectRatio="none" aria-hidden="true"><path d={path} /></svg>;
}
export default ClipWaveform;
