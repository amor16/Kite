import React from "react";

export interface KiteLogoProps {
  size?: number;
  className?: string;
}

/** 极简双面菱形几何风筝（随 currentColor 自动适配深/浅/包豪斯） */
export const KiteLogo: React.FC<KiteLogoProps> = ({ size = 24, className }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 28 28"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    className={className}
    aria-label="Kite"
  >
    {/* 左翼主面 */}
    <path d="M14 2.5L5.5 11.5L13.6 20.2L14 2.5Z" fill="currentColor" />
    {/* 右翼次面（保留轻微几何折面分割线） */}
    <path
      d="M14 2.5L22.5 11.5L13.6 20.2"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinejoin="round"
    />
    {/* 尾线 */}
    <path
      d="M13.6 20.2C13.2 22.8 11.2 24.4 9 25.2C11.4 25.7 13.8 25.3 15.6 24.2"
      stroke="currentColor"
      strokeWidth="1.6"
      strokeLinecap="round"
    />
  </svg>
);
