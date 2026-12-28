import type { Transition } from "motion/react";

export const kiteSpring = {
  // 按钮、图标、小状态切换：干脆利落
  snappy: { type: "spring", stiffness: 520, damping: 36, mass: 0.8 },
  // 胶囊展开微卡 / 搜索联想弹出：可随时打断并顺滑回弹
  popover: { type: "spring", stiffness: 400, damping: 30, mass: 0.85 },
} satisfies Record<string, Transition>;
