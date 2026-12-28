import React from "react";
import { CloudSun, Moon, Sun } from "lucide-react";
import { useWidgetDataStore } from "../../stores/useWidgetDataStore";
import { usePrefsStore } from "../../stores/usePrefsStore";

export const WeatherCapsule: React.FC<{
  active?: boolean;
  onClick?: () => void;
  onMouseDown?: (e: React.MouseEvent) => void;
}> = ({ active, onClick, onMouseDown }) => {
  const { weather } = useWidgetDataStore();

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
      <Sun className="w-4 h-4 shrink-0" style={{ color: "var(--kite-w-clipboard)" }} />
      <span className="kite-tabular text-[13px] font-medium">
        {weather.condition} {weather.temp}°
      </span>
    </button>
  );
};

export const WeatherBody: React.FC = () => {
  const { resolvedLocale } = usePrefsStore();
  const { weather } = useWidgetDataStore();
  const isEn = resolvedLocale === "en";

  return (
    <div>
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-baseline gap-2 min-w-0">
          <span
            className="kite-tabular text-[26px] font-semibold leading-none tracking-tight"
            style={{ color: "var(--kite-text-primary)" }}
          >
            {weather.temp}°
          </span>
          <div className="flex flex-col min-w-0">
            <span className="text-[12px] font-medium truncate" style={{ color: "var(--kite-text-primary)" }}>
              {weather.condition}
            </span>
            <span className="text-[10px] truncate" style={{ color: "var(--kite-text-muted)" }}>
              {weather.city}
            </span>
          </div>
        </div>
        <span
          className="px-2 py-0.5 rounded-full text-[11px] font-medium text-white shrink-0"
          style={{ background: "var(--kite-w-todo)" }}
        >
          {isEn ? `AQI ${weather.aqi}` : `空气 ${weather.aqiLabel} ${weather.aqi}`}
        </span>
      </div>

      <div className="mt-3 grid grid-cols-4 gap-1.5 text-center">
        {weather.hourly.map((h) => (
          <div
            key={h.hour}
            className="py-1.5 px-1 rounded-[9px]"
            style={{
              background: "var(--kite-row-bg)",
              border: "var(--kite-border-width) solid var(--kite-border-soft)",
            }}
          >
            <div className="text-[10px]" style={{ color: "var(--kite-text-muted)" }}>
              {h.hour}
            </div>
            <div className="my-1 flex justify-center">
              {h.icon === "moon" ? (
                <Moon className="w-3.5 h-3.5" style={{ color: "var(--kite-w-weather)" }} />
              ) : h.icon === "cloud" ? (
                <CloudSun className="w-3.5 h-3.5" style={{ color: "var(--kite-w-weather)" }} />
              ) : (
                <Sun className="w-3.5 h-3.5" style={{ color: "var(--kite-w-clipboard)" }} />
              )}
            </div>
            <div className="kite-tabular text-[12px] font-semibold" style={{ color: "var(--kite-text-primary)" }}>
              {h.temp}°
            </div>
          </div>
        ))}
      </div>

      <div className="mt-2.5 flex items-center justify-between text-[11px]" style={{ color: "var(--kite-text-muted)" }}>
        <span>{isEn ? `Humidity ${weather.humidity}%` : `湿度 ${weather.humidity}%`}</span>
        <span>{weather.wind}</span>
      </div>
    </div>
  );
};
