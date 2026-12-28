import React, { useState } from "react";
import { Check, ClipboardList, Copy, Pin } from "lucide-react";
import {
  copyClipboardText,
  togglePinClipboardText,
  useWidgetDataStore,
} from "../../stores/useWidgetDataStore";
import { usePrefsStore } from "../../stores/usePrefsStore";

const HEX_COLOR_RE = /^#([0-9a-fA-F]{6}|[0-9a-fA-F]{3})$/;

export const ClipboardCapsule: React.FC<{
  active?: boolean;
  onClick?: () => void;
  onMouseDown?: (e: React.MouseEvent) => void;
}> = ({ active, onClick, onMouseDown }) => {
  const { resolvedLocale } = usePrefsStore();
  const { clipboard } = useWidgetDataStore();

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
      <ClipboardList className="w-4 h-4 shrink-0" style={{ color: "var(--kite-w-clipboard)" }} />
      <span className="kite-tabular text-[13px] font-medium">
        {resolvedLocale === "en" ? "Clip" : "剪贴板"} · {clipboard.items.length}
      </span>
    </button>
  );
};

export const ClipboardBody: React.FC = () => {
  const { resolvedLocale } = usePrefsStore();
  const { clipboard } = useWidgetDataStore();
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [onlyPinned, setOnlyPinned] = useState(false);
  const [filterText, setFilterText] = useState("");
  const isEn = resolvedLocale === "en";

  const pinnedSet = new Set(clipboard.pinnedTexts);
  const kw = filterText.trim().toLowerCase();
  const list = clipboard.items.filter((it) => {
    if (onlyPinned && !pinnedSet.has(it.text)) return false;
    if (kw && !it.text.toLowerCase().includes(kw)) return false;
    return true;
  });

  return (
    <div>
      {clipboard.items.length > 3 && (
        <input
          value={filterText}
          onChange={(e) => setFilterText(e.target.value)}
          placeholder={isEn ? "Filter history..." : "筛选剪贴板记录..."}
          className="mb-2 w-full h-7 px-2.5 rounded-[8px] text-[11px] outline-none"
          style={{
            background: "var(--kite-input-bg)",
            color: "var(--kite-text-primary)",
            border: "var(--kite-border-width) solid var(--kite-border-soft)",
          }}
        />
      )}

      <div className="space-y-1 max-h-[180px] overflow-y-auto kite-pinned-scroll pr-1">
        {list.length === 0 ? (
          <div className="text-[11px] py-4 text-center" style={{ color: "var(--kite-text-muted)" }}>
            {isEn ? "No clipboard items" : "暂无匹配的剪贴板记录"}
          </div>
        ) : (
          list.slice(0, 10).map((item) => {
            const isColor = HEX_COLOR_RE.test(item.text.trim());
            const isPinned = pinnedSet.has(item.text);
            const justCopied = copiedId === item.id;
            return (
              <div
                key={item.id}
                onClick={() => {
                  copyClipboardText(item.text);
                  setCopiedId(item.id);
                  window.setTimeout(() => setCopiedId(null), 1100);
                }}
                className="flex items-center gap-2 px-2 py-1.5 rounded-[8px] cursor-pointer hover:bg-[var(--kite-surface-hover)] transition-colors"
                style={{
                  background: "var(--kite-row-bg)",
                  border: "var(--kite-border-width) solid transparent",
                }}
              >
                {isColor && (
                  <span
                    className="w-3.5 h-3.5 rounded-[4px] shrink-0 border"
                    style={{
                      background: item.text.trim(),
                      borderColor: "var(--kite-border-color)",
                    }}
                  />
                )}
                <span
                  className="flex-1 min-w-0 truncate text-[12px] font-mono"
                  style={{ color: "var(--kite-text-primary)" }}
                >
                  {item.text}
                </span>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    togglePinClipboardText(item.text);
                  }}
                  title={isPinned ? (isEn ? "Unpin" : "取消置顶") : isEn ? "Pin" : "置顶"}
                  className="p-1 rounded hover:bg-[var(--kite-surface-active)]"
                  style={{
                    color: isPinned ? "var(--kite-w-clipboard)" : "var(--kite-text-muted)",
                  }}
                >
                  <Pin className="w-3 h-3" />
                </button>
                <span style={{ color: justCopied ? "var(--kite-w-todo)" : "var(--kite-text-muted)" }}>
                  {justCopied ? <Check className="w-3 h-3" /> : <Copy className="w-3 h-3" />}
                </span>
              </div>
            );
          })
        )}
      </div>

      <div className="mt-2 flex items-center justify-between text-[11px]" style={{ color: "var(--kite-text-muted)" }}>
        <span className="kite-tabular">
          {isEn ? `${clipboard.items.length} items` : `共 ${clipboard.items.length} 条`}
        </span>
        <button
          type="button"
          onClick={() => setOnlyPinned((v) => !v)}
          className="px-2 py-0.5 rounded-[6px] hover:bg-[var(--kite-surface-hover)] transition-colors"
          style={{
            color: onlyPinned ? "var(--kite-w-clipboard)" : "var(--kite-text-muted)",
            background: onlyPinned ? "var(--kite-control-bg)" : "transparent",
          }}
        >
          {onlyPinned
            ? isEn
              ? "Show All"
              : "查看全部"
            : isEn
              ? `Pinned (${clipboard.pinnedTexts.length})`
              : `仅看置顶 (${clipboard.pinnedTexts.length})`}
        </button>
      </div>
    </div>
  );
};
