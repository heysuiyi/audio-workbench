import type { HTMLAttributes, ReactNode } from "react";

export interface AppProps extends HTMLAttributes<HTMLDivElement> {
  children: ReactNode;
}

function App({ children, ...containerProps }: AppProps) {
  return <div {...containerProps}>{children}</div>;
}

export default App;
