declare module "*.png" {
  const src: string;
  export default src;
}

interface Window {
  chrome?: {
    webview?: {
      postMessage: (message: unknown) => void;
      addEventListener?: (type: "message", listener: (ev: { data: unknown }) => void) => void;
      removeEventListener?: (type: "message", listener: (ev: { data: unknown }) => void) => void;
    };
  };
}
