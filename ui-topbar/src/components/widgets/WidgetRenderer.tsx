import React from "react";
import type { WidgetId } from "../../types/widgets";
import { ClipboardBody, ClipboardCapsule } from "./ClipboardWidget";
import { CountdownBody, CountdownCapsule } from "./CountdownWidget";
import { MusicBody, MusicCapsule } from "./MusicWidget";
import { ScratchpadBody, ScratchpadCapsule } from "./ScratchpadWidget";
import { SysmonBody, SysmonCapsule } from "./SysmonWidget";

export function WidgetCapsuleView({
  id,
  active,
  onClick,
  onMouseDown,
}: {
  id: WidgetId;
  active?: boolean;
  onClick?: () => void;
  onMouseDown?: (e: React.MouseEvent) => void;
}) {
  switch (id) {
    case "countdown":
      return <CountdownCapsule active={active} onClick={onClick} onMouseDown={onMouseDown} />;
    case "music":
      return <MusicCapsule active={active} onClick={onClick} onMouseDown={onMouseDown} />;
    case "clipboard":
      return <ClipboardCapsule active={active} onClick={onClick} onMouseDown={onMouseDown} />;
    case "sysmon":
      return <SysmonCapsule active={active} onClick={onClick} onMouseDown={onMouseDown} />;
    case "scratchpad":
      return <ScratchpadCapsule active={active} onClick={onClick} onMouseDown={onMouseDown} />;
  }
}

export function WidgetBodyView({
  id,
  mode,
}: {
  id: WidgetId;
  mode: "popover" | "panel";
}) {
  const compact = mode === "popover";
  switch (id) {
    case "countdown":
      return <CountdownBody />;
    case "music":
      return <MusicBody compact={compact} />;
    case "clipboard":
      return <ClipboardBody />;
    case "sysmon":
      return <SysmonBody />;
    case "scratchpad":
      return <ScratchpadBody />;
  }
}
