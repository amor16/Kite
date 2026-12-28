import React, { useState } from "react";
import { ArrowLeftRight, Check, Copy, Languages } from "lucide-react";
import {
  copyClipboardText,
  toggleTranslateDirection,
  translateQuick,
  useWidgetDataStore,
} from "../../stores/useWidgetDataStore";
import { usePrefsStore } from "../../stores/usePrefsStore";

export const TranslateCapsule: React.FC<{
  active?: boolean;
  onClick?: () => void;
  onMouseDown?: (e: React.MouseEvent) => void;
}> = ({ active, onClick, onMouseDown }) => {
  const { translate } = useWidgetDataStore();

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
      <Languages className="w-4 h-4 shrink-0" style={{ color: "var(--kite-w-translate)" }} />
      <span className="text-[13px] font-medium">
        {translate.direction === "en2zh" ? "译 EN↔中" : "译 中↔EN"}
      </span>
    </button>
  );
};

export const TranslateBody: React.FC = () => {
  const { resolvedLocale } = usePrefsStore();
  const { translate } = useWidgetDataStore();
  const [copied, setCopied] = useState(false);
  const isEn = resolvedLocale === "en";

  return (
    <div className="space-y-2">
      <div
        className="flex items-center gap-1.5 px-2.5 h-8 rounded-[9px]"
        style={{
          background: "var(--kite-input-bg)",
          border: "var(--kite-border-width) solid var(--kite-border-soft)",
        }}
      >
        <input
          value={translate.input}
          onChange={(e) => translateQuick(e.target.value)}
          placeholder={isEn ? "Enter word or term..." : "输入单词或术语..."}
          className="flex-1 min-w-0 bg-transparent outline-none text-[12px]"
          style={{ color: "var(--kite-text-primary)" }}
        />
        {translate.input && (
          <button
            type="button"
            onClick={() => translateQuick("")}
            aria-label={isEn ? "Clear" : "清空"}
            className="text-[11px] px-1 hover:opacity-100 opacity-60"
            style={{ color: "var(--kite-text-muted)" }}
          >
            ×
          </button>
        )}
        <button
          type="button"
          onClick={toggleTranslateDirection}
          className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px] font-medium shrink-0"
          style={{
            background: "var(--kite-control-bg)",
            color: "var(--kite-text-secondary)",
          }}
        >
          <span>{translate.direction === "en2zh" ? "EN → ZH" : "ZH → EN"}</span>
          <ArrowLeftRight className="w-2.5 h-2.5" />
        </button>
      </div>

      <div
        className="flex items-start justify-between gap-2 px-2.5 py-2 rounded-[9px] text-[12px] min-h-[38px]"
        style={{
          background: "var(--kite-row-bg)",
          color: "var(--kite-text-primary)",
          border: "var(--kite-border-width) solid var(--kite-border-soft)",
        }}
      >
        <span className="flex-1 min-w-0 whitespace-pre-wrap break-words leading-relaxed">
          {translate.output || (isEn ? "Translation..." : "译文结果...")}
        </span>
        {translate.output && (
          <button
            type="button"
            onClick={() => {
              copyClipboardText(translate.output);
              setCopied(true);
              window.setTimeout(() => setCopied(false), 1100);
            }}
            className="shrink-0 p-1 rounded hover:bg-[var(--kite-surface-hover)]"
            style={{ color: copied ? "var(--kite-w-todo)" : "var(--kite-text-muted)" }}
          >
            {copied ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
          </button>
        )}
      </div>
    </div>
  );
};
