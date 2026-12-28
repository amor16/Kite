import {
  Activity,
  ClipboardList,
  Hourglass,
  Music,
  StickyNote,
} from "lucide-react";
import type { WidgetId } from "../../types/widgets";

export function WidgetGlyph({
  id,
  className = "w-5 h-5",
}: {
  id: WidgetId;
  className?: string;
}) {
  switch (id) {
    case "countdown":
      return <Hourglass className={className} strokeWidth={2.1} />;
    case "music":
      return <Music className={className} strokeWidth={2.1} />;
    case "clipboard":
      return <ClipboardList className={className} strokeWidth={2.1} />;
    case "sysmon":
      return <Activity className={className} strokeWidth={2.1} />;
    case "scratchpad":
      return <StickyNote className={className} strokeWidth={2.1} />;
  }
}

export function formatMmSs(totalSec: number): string {
  const safe = Math.max(0, Math.floor(totalSec));
  const m = Math.floor(safe / 60);
  const s = safe % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}
