import React, { useState } from "react";
import { Check, Copy, StickyNote, Trash2 } from "lucide-react";
import {
  copyClipboardText,
  setScratchpadText,
  useWidgetDataStore,
} from "../../stores/useWidgetDataStore";
import { usePrefsStore } from "../../stores/usePrefsStore";

export const ScratchpadCapsule: React.FC<{
  active?: boolean;
  onClick?: () => void;
  onMouseDown?: (e: React.MouseEvent) => void;
}> = ({ active, onClick, onMouseDown }) => {
  const { resolvedLocale } = usePrefsStore();
  const { scratchpad } = useWidgetDataStore();
  const lines = scratchpad.text.trim() ? scratchpad.text.trim().split(/\r?\n/).length : 0;

  return (
    <button
      type="button"
      onMouseDown={onMouseDown}
      onClick={onClick}
      className={[
        "kite-island-pill",
        active ? "kite-island-pill--active" : "",
      ].join(" ")}
    >
      <StickyNote className="w-4 h-4 shrink-0" style={{ color: "var(--kite-w-scratchpad)" }} />
      <span className="kite-tabular text-[13px] font-medium">
        {resolvedLocale === "en" ? "Notes" : "速记"} · {lines}
      </span>
    </button>
  );
};

export const ScratchpadBody: React.FC = () => {
  const { resolvedLocale } = usePrefsStore();
  const { scratchpad } = useWidgetDataStore();
  const [copied, setCopied] = useState(false);
  const isEn = resolvedLocale === "en";
  const hasText = scratchpad.text.length > 0;
  const lines = scratchpad.text.trim() ? scratchpad.text.trim().split(/\r?\n/).length : 0;

  return (
    <div>
      <textarea
        value={scratchpad.text}
        onChange={(e) => setScratchpadText(e.target.value)}
        placeholder={isEn ? "Quick notes, snippets, ideas..." : "随手记录草稿、代码片段或待查项..."}
        rows={4}
        className="w-full p-2.5 rounded-[10px] text-[12px] leading-relaxed resize-none outline-none"
        style={{
          background: "var(--kite-input-bg)",
          color: "var(--kite-text-primary)",
          border: "var(--kite-border-width) solid var(--kite-border-soft)",
        }}
      />
      <div className="mt-2 flex items-center justify-between text-[11px]">
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            disabled={!hasText}
            onClick={() => {
              copyClipboardText(scratchpad.text);
              setCopied(true);
              window.setTimeout(() => setCopied(false), 1100);
            }}
            className="kite-control-btn inline-flex items-center gap-1 px-2 py-1 rounded-[7px] disabled:opacity-45"
          >
            {copied ? <Check className="w-3 h-3" /> : <Copy className="w-3 h-3" />}
            <span>{copied ? (isEn ? "Copied" : "已复制") : isEn ? "Copy" : "复制"}</span>
          </button>
          <button
            type="button"
            disabled={!hasText}
            onClick={() => setScratchpadText("")}
            className="inline-flex items-center gap-1 px-2 py-1 rounded-[7px] hover:bg-[var(--kite-surface-hover)] disabled:opacity-40"
            style={{ color: "var(--kite-w-scratchpad)" }}
          >
            <Trash2 className="w-3 h-3" />
            <span>{isEn ? "Clear" : "清空"}</span>
          </button>
        </div>
        <span className="kite-tabular" style={{ color: "var(--kite-text-muted)" }}>
          {isEn ? `${lines} ln · ${scratchpad.text.length}` : `${lines} 行 · ${scratchpad.text.length} 字`}
        </span>
      </div>
    </div>
  );
};
