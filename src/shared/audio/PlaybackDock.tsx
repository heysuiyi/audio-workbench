import { createContext, useContext, type ComponentPropsWithRef } from "react";
import { createPortal } from "react-dom";

export const PlaybackDockTarget = createContext<HTMLDivElement | null>(null);

function PlaybackDock(props: ComponentPropsWithRef<"div">) {
  const target = useContext(PlaybackDockTarget);
  return target ? createPortal(<div {...props} />, target) : null;
}

export default PlaybackDock;
