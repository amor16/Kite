import React, { useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  Battery,
  BatteryCharging,
  BatteryLow,
  BatteryMedium,
  BatteryWarning,
  BellOff,
  Bluetooth,
  BluetoothOff,
  Check,
  ChevronRight,
  ExternalLink,
  Eye,
  EyeOff,
  Headphones,
  Keyboard,
  Laptop,
  Loader2,
  Lock,
  Monitor,
  Mouse,
  Plug,
  RefreshCw,
  Settings,
  SlidersHorizontal,
  Smartphone,
  Sun,
  Volume1,
  Volume2,
  VolumeX,
  Wifi,
  WifiHigh,
  WifiLow,
  WifiOff,
  Zap,
} from "lucide-react";
import {
  connectWifiNetwork,
  disconnectWifiNetwork,
  openSystemSettings,
  refreshBluetoothDevices,
  refreshWifiNetworks,
  setSystemBluetooth,
  setSystemBrightness,
  setSystemKeepAwake,
  setSystemVolume,
  setSystemWifi,
  toggleLocalDnd,
  toggleSystemMute,
  useWidgetDataStore,
  type BluetoothDeviceItem,
} from "../../stores/useWidgetDataStore";
import { usePrefsStore } from "../../stores/usePrefsStore";

function formatRemaining(min: number, isEn: boolean): string {
  const h = Math.floor(min / 60);
  const m = min % 60;
  if (h > 0 && m > 0) return isEn ? `${h}h ${m}m left` : `预计可用 ${h}小时${m}分`;
  if (h > 0) return isEn ? `${h}h left` : `预计可用 ${h}小时`;
  return isEn ? `${m}m left` : `预计可用 ${m}分钟`;
}

function BatteryIcon({
  percent,
  charging,
  saver,
  className = "w-4 h-4",
}: {
  percent: number;
  charging: boolean;
  saver: boolean;
  className?: string;
}) {
  if (charging) {
    return (
      <BatteryCharging
        className={className}
        style={{ color: "var(--kite-w-todo)" }}
      />
    );
  }
  if (percent <= 15) {
    return (
      <BatteryWarning
        className={className}
        style={{ color: "var(--kite-w-pomodoro)" }}
      />
    );
  }
  if (saver) {
    return (
      <BatteryLow
        className={className}
        style={{ color: "var(--kite-w-clipboard)" }}
      />
    );
  }
  if (percent <= 55) {
    return <BatteryMedium className={className} />;
  }
  return <Battery className={className} />;
}

function WifiSignalIcon({ signal, className = "w-4 h-4" }: { signal: number; className?: string }) {
  if (signal >= 70) return <Wifi className={className} />;
  if (signal >= 35) return <WifiHigh className={className} />;
  return <WifiLow className={className} />;
}

function BluetoothKindIcon({ kind }: { kind: BluetoothDeviceItem["kind"] }) {
  switch (kind) {
    case "audio":
      return <Headphones className="w-3.5 h-3.5 shrink-0" />;
    case "mouse":
      return <Mouse className="w-3.5 h-3.5 shrink-0" />;
    case "keyboard":
      return <Keyboard className="w-3.5 h-3.5 shrink-0" />;
    case "phone":
      return <Smartphone className="w-3.5 h-3.5 shrink-0" />;
    case "computer":
      return <Laptop className="w-3.5 h-3.5 shrink-0" />;
    default:
      return <Bluetooth className="w-3.5 h-3.5 shrink-0" />;
  }
}

/**
 * 顶部胶囊右侧常驻的系统状态图标组（控制中心图标 + 网络 / 蓝牙 / 静音提醒 / 电池），点击展开控制中心。
 */
export const SystemStatusTrigger: React.FC<{
  active: boolean;
  onClick: () => void;
}> = ({ active, onClick }) => {
  const { resolvedLocale } = usePrefsStore();
  const { controls } = useWidgetDataStore();
  const isEn = resolvedLocale === "en";

  const VolumeIcon =
    controls.muted || controls.volume === 0
      ? VolumeX
      : controls.volume < 45
        ? Volume1
        : Volume2;

  return (
    <button
      type="button"
      data-popover-trigger="controls"
      onClick={onClick}
      aria-expanded={active}
      title={isEn ? "System Controls" : "电脑快捷控制"}
      className={[
        "kite-island-pill h-[36px] px-2.5 gap-2 shrink-0 cursor-pointer",
        active ? "kite-island-pill--active" : "",
      ].join(" ")}
      style={{
        borderColor: active ? "var(--kite-w-controls)" : undefined,
      }}
    >
      <SlidersHorizontal
        className="w-3.5 h-3.5 shrink-0"
        style={{ color: active ? "var(--kite-w-controls)" : "var(--kite-text-primary)" }}
      />

      {(controls.wifiSupported || controls.wifiConnected) &&
        (!controls.wifi ? (
          <WifiOff
            className="w-3.5 h-3.5 shrink-0 opacity-55"
            style={{ color: "var(--kite-text-muted)" }}
          />
        ) : controls.wifiConnected ? (
          <span
            className="inline-flex items-center shrink-0"
            style={{ color: "var(--kite-accent)" }}
          >
            <WifiSignalIcon signal={controls.wifiSignal} className="w-3.5 h-3.5 shrink-0" />
          </span>
        ) : (
          <Wifi className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--kite-text-secondary)" }} />
        ))}

      {controls.bluetoothSupported && controls.bluetooth && (
        <Bluetooth className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--kite-accent)" }} />
      )}

      {controls.dnd && (
        <BellOff className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--kite-w-clipboard)" }} />
      )}

      {(controls.muted || controls.volume === 0) && (
        <VolumeIcon
          className="w-3.5 h-3.5 shrink-0"
          style={{ color: "var(--kite-w-pomodoro)" }}
        />
      )}

      {controls.hasBattery && (
        <span className="inline-flex items-center gap-1 shrink-0">
          <BatteryIcon
            percent={controls.batteryPercent}
            charging={controls.batteryCharging}
            saver={controls.batterySaver}
            className="w-4 h-4 shrink-0"
          />
          <span
            className="kite-tabular text-[11px] font-medium"
            style={{ color: "var(--kite-text-primary)" }}
          >
            {controls.batteryPercent}%
          </span>
        </span>
      )}
    </button>
  );
};

/**
 * 顶部胶囊右侧展开的常驻电脑控制中心浮层（含 Wi-Fi / 蓝牙二级管理页）。
 */
export const SystemControlsPanel: React.FC<{
  onLayoutChange?: () => void;
}> = ({ onLayoutChange }) => {
  const { resolvedLocale } = usePrefsStore();
  const { controls, wifiNetworks, bluetoothDevices } = useWidgetDataStore();
  const isEn = resolvedLocale === "en";

  const [page, setPage] = useState<"main" | "wifi" | "bluetooth">("main");
  const [selectedSsid, setSelectedSsid] = useState<string | null>(null);
  const [wifiPassword, setWifiPassword] = useState("");
  const [showPwd, setShowPwd] = useState(false);

  const brightnessRowRef = useRef<HTMLDivElement | null>(null);
  const volumeRowRef = useRef<HTMLDivElement | null>(null);
  const controlsRef = useRef(controls);
  controlsRef.current = controls;

  useEffect(() => {
    if (page !== "main") return;
    const WHEEL_STEP = 5;

    const handleBrightnessWheel = (e: WheelEvent) => {
      const cur = controlsRef.current;
      if (!cur.brightnessSupported || e.deltaY === 0) return;
      e.preventDefault();
      e.stopPropagation();
      const delta = e.deltaY < 0 ? WHEEL_STEP : -WHEEL_STEP;
      const next = Math.max(0, Math.min(100, cur.brightness + delta));
      if (next !== cur.brightness) {
        setSystemBrightness(next);
      }
    };

    const handleVolumeWheel = (e: WheelEvent) => {
      if (e.deltaY === 0) return;
      e.preventDefault();
      e.stopPropagation();
      const cur = controlsRef.current;
      const delta = e.deltaY < 0 ? WHEEL_STEP : -WHEEL_STEP;
      const base = cur.muted ? 0 : cur.volume;
      const next = Math.max(0, Math.min(100, base + delta));
      if (next !== base || (cur.muted && delta > 0)) {
        setSystemVolume(next);
      }
    };

    const brightnessEl = brightnessRowRef.current;
    const volumeEl = volumeRowRef.current;
    brightnessEl?.addEventListener("wheel", handleBrightnessWheel, { passive: false });
    volumeEl?.addEventListener("wheel", handleVolumeWheel, { passive: false });
    return () => {
      brightnessEl?.removeEventListener("wheel", handleBrightnessWheel);
      volumeEl?.removeEventListener("wheel", handleVolumeWheel);
    };
  }, [page]);

  useEffect(() => {
    onLayoutChange?.();
    const id = window.requestAnimationFrame(() => onLayoutChange?.());
    return () => window.cancelAnimationFrame(id);
  }, [
    page,
    selectedSsid,
    wifiNetworks.items.length,
    wifiNetworks.error,
    bluetoothDevices.items.length,
    onLayoutChange,
  ]);

  const openWifiPage = () => {
    setPage("wifi");
    setSelectedSsid(null);
    setWifiPassword("");
    refreshWifiNetworks();
  };

  const openBluetoothPage = () => {
    setPage("bluetooth");
    refreshBluetoothDevices();
  };

  if (page === "wifi") {
    return (
      <div className="space-y-2.5">
        <div className="flex items-center justify-between gap-2">
          <button
            type="button"
            onClick={() => setPage("main")}
            className="inline-flex items-center gap-1.5 text-[12px] font-medium px-1.5 py-1 rounded-[7px] hover:bg-[var(--kite-surface-hover)] cursor-pointer"
            style={{ color: "var(--kite-text-primary)" }}
          >
            <ArrowLeft className="w-3.5 h-3.5" />
            <span>Wi-Fi</span>
          </button>

          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={!controls.wifi || wifiNetworks.loading}
              onClick={refreshWifiNetworks}
              title={isEn ? "Refresh" : "刷新热点"}
              className="p-1.5 rounded-[7px] hover:bg-[var(--kite-surface-hover)] disabled:opacity-40 cursor-pointer"
              style={{ color: "var(--kite-text-secondary)" }}
            >
              <RefreshCw
                className={["w-3.5 h-3.5", wifiNetworks.loading ? "animate-spin" : ""].join(" ")}
              />
            </button>
            <button
              type="button"
              disabled={!controls.wifiSupported}
              onClick={() => {
                const next = !controls.wifi;
                setSystemWifi(next);
                if (next) {
                  window.setTimeout(() => refreshWifiNetworks(), 1200);
                }
              }}
              className="px-2.5 h-6 rounded-full text-[11px] font-medium transition-colors cursor-pointer disabled:opacity-40"
              style={{
                background: controls.wifi ? "var(--kite-accent-solid)" : "var(--kite-control-bg)",
                color: controls.wifi ? "#ffffff" : "var(--kite-text-secondary)",
              }}
            >
              {controls.wifi ? (isEn ? "On" : "已开") : isEn ? "Off" : "已关"}
            </button>
          </div>
        </div>

        {wifiNetworks.error && (
          <div
            className="px-2.5 py-1.5 rounded-[8px] text-[11px]"
            style={{
              background: "rgba(239, 68, 68, 0.14)",
              color: "var(--kite-danger-text)",
            }}
          >
            {wifiNetworks.error}
          </div>
        )}

        {!controls.wifi ? (
          <div
            className="py-6 text-center rounded-[10px] space-y-2"
            style={{ background: "var(--kite-row-bg)" }}
          >
            <WifiOff
              className="w-6 h-6 mx-auto opacity-60"
              style={{ color: "var(--kite-text-muted)" }}
            />
            <div className="text-[12px]" style={{ color: "var(--kite-text-secondary)" }}>
              {isEn ? "Wi-Fi is turned off" : "Wi-Fi 已关闭"}
            </div>
            {controls.wifiSupported && (
              <button
                type="button"
                onClick={() => {
                  setSystemWifi(true);
                  window.setTimeout(() => refreshWifiNetworks(), 1200);
                }}
                className="px-3 py-1 rounded-[7px] text-[11px] font-medium text-white cursor-pointer"
                style={{ background: "var(--kite-accent-solid)" }}
              >
                {isEn ? "Turn on Wi-Fi" : "开启 Wi-Fi"}
              </button>
            )}
          </div>
        ) : (
          <div className="max-h-[224px] overflow-y-auto kite-pinned-scroll space-y-1 pr-0.5">
            {wifiNetworks.loading && wifiNetworks.items.length === 0 ? (
              <div
                className="py-6 flex items-center justify-center gap-2 text-[12px]"
                style={{ color: "var(--kite-text-muted)" }}
              >
                <Loader2 className="w-4 h-4 animate-spin" />
                <span>{isEn ? "Scanning networks..." : "正在扫描附近热点..."}</span>
              </div>
            ) : wifiNetworks.items.length === 0 ? (
              <div
                className="py-6 text-center text-[12px]"
                style={{ color: "var(--kite-text-muted)" }}
              >
                {isEn ? "No Wi-Fi networks found" : "暂未发现可用热点"}
              </div>
            ) : (
              wifiNetworks.items.map((net) => {
                const expanded = selectedSsid === net.ssid;
                const busy =
                  wifiNetworks.busySsid === net.ssid ||
                  (net.connected && wifiNetworks.busySsid === "__disconnect__");
                const needsPassword = net.secured && !net.hasProfile;
                return (
                  <div
                    key={net.ssid}
                    className="rounded-[9px] transition-colors"
                    style={{
                      background:
                        net.connected || expanded
                          ? "var(--kite-surface-hover)"
                          : "var(--kite-row-bg)",
                      border: net.connected
                        ? "1px solid var(--kite-accent)"
                        : "var(--kite-border-width) solid var(--kite-border-soft)",
                    }}
                  >
                    <button
                      type="button"
                      onClick={() => {
                        if (expanded) {
                          setSelectedSsid(null);
                        } else {
                          setSelectedSsid(net.ssid);
                          setWifiPassword("");
                          setShowPwd(false);
                        }
                      }}
                      className="w-full flex items-center justify-between gap-2 px-2.5 py-2 text-left cursor-pointer"
                    >
                      <span className="flex items-center gap-2 min-w-0">
                        <span
                          style={{
                            color: net.connected
                              ? "var(--kite-accent)"
                              : "var(--kite-text-secondary)",
                          }}
                        >
                          <WifiSignalIcon signal={net.signal} className="w-4 h-4 shrink-0" />
                        </span>
                        <span className="min-w-0">
                          <span
                            className="block text-[12px] font-medium truncate"
                            style={{ color: "var(--kite-text-primary)" }}
                          >
                            {net.ssid}
                          </span>
                          <span
                            className="block text-[10px]"
                            style={{
                              color: net.connected
                                ? "var(--kite-w-todo)"
                                : "var(--kite-text-muted)",
                            }}
                          >
                            {net.connected
                              ? isEn
                                ? "Connected · Secured"
                                : "已连接"
                              : net.hasProfile
                                ? isEn
                                  ? "Saved"
                                  : "已保存配置"
                                : net.secured
                                  ? net.auth
                                  : isEn
                                    ? "Open"
                                    : "开放网络"}
                            {` · ${net.signal}%`}
                          </span>
                        </span>
                      </span>

                      <span className="flex items-center gap-1.5 shrink-0">
                        {net.secured && !net.connected && (
                          <Lock
                            className="w-3 h-3 opacity-70"
                            style={{ color: "var(--kite-text-muted)" }}
                          />
                        )}
                        {net.connected && (
                          <Check className="w-3.5 h-3.5" style={{ color: "var(--kite-w-todo)" }} />
                        )}
                      </span>
                    </button>

                    {expanded && (
                      <div className="px-2.5 pb-2.5 pt-0.5 space-y-2">
                        {net.connected ? (
                          <div className="flex justify-end">
                            <button
                              type="button"
                              disabled={busy}
                              onClick={disconnectWifiNetwork}
                              className="inline-flex items-center gap-1.5 px-3 h-7 rounded-[7px] text-[11px] font-medium cursor-pointer disabled:opacity-50"
                              style={{
                                background: "var(--kite-control-bg)",
                                color: "var(--kite-text-primary)",
                                border: "var(--kite-border-width) solid var(--kite-border-soft)",
                              }}
                            >
                              {busy && <Loader2 className="w-3 h-3 animate-spin" />}
                              <span>{isEn ? "Disconnect" : "断开连接"}</span>
                            </button>
                          </div>
                        ) : (
                          <form
                            className="space-y-2"
                            onSubmit={(e) => {
                              e.preventDefault();
                              if (needsPassword && !wifiPassword.trim()) return;
                              connectWifiNetwork(
                                net.ssid,
                                needsPassword ? wifiPassword : undefined,
                              );
                            }}
                          >
                            {needsPassword && (
                              <div
                                className="flex items-center gap-1 px-2 h-7 rounded-[7px]"
                                style={{
                                  background: "var(--kite-input-bg)",
                                  border: "var(--kite-border-width) solid var(--kite-border-soft)",
                                }}
                              >
                                <input
                                  autoFocus
                                  type={showPwd ? "text" : "password"}
                                  value={wifiPassword}
                                  onChange={(e) => setWifiPassword(e.target.value)}
                                  placeholder={isEn ? "Enter Wi-Fi password..." : "输入 Wi-Fi 密码..."}
                                  className="flex-1 min-w-0 bg-transparent outline-none text-[11px]"
                                  style={{ color: "var(--kite-text-primary)" }}
                                />
                                <button
                                  type="button"
                                  onClick={() => setShowPwd((v) => !v)}
                                  className="p-0.5 opacity-70 hover:opacity-100 cursor-pointer"
                                  style={{ color: "var(--kite-text-muted)" }}
                                >
                                  {showPwd ? (
                                    <EyeOff className="w-3 h-3" />
                                  ) : (
                                    <Eye className="w-3 h-3" />
                                  )}
                                </button>
                              </div>
                            )}
                            <div className="flex justify-end">
                              <button
                                type="submit"
                                disabled={busy || (needsPassword && !wifiPassword.trim())}
                                className="inline-flex items-center gap-1.5 px-3 h-7 rounded-[7px] text-[11px] font-medium text-white cursor-pointer disabled:opacity-45"
                                style={{ background: "var(--kite-accent-solid)" }}
                              >
                                {busy && <Loader2 className="w-3 h-3 animate-spin" />}
                                <span>{isEn ? "Connect" : "连接"}</span>
                              </button>
                            </div>
                          </form>
                        )}
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        )}

        <button
          type="button"
          onClick={() => openSystemSettings("wifi")}
          className="w-full inline-flex items-center justify-center gap-1.5 h-7 rounded-[8px] text-[11px] hover:bg-[var(--kite-surface-hover)] cursor-pointer"
          style={{
            background: "var(--kite-control-bg)",
            color: "var(--kite-text-secondary)",
          }}
        >
          <Settings className="w-3 h-3 opacity-80" />
          <span>{isEn ? "More Wi-Fi Settings" : "更多 Wi-Fi 设置"}</span>
        </button>
      </div>
    );
  }

  if (page === "bluetooth") {
    return (
      <div className="space-y-2.5">
        <div className="flex items-center justify-between gap-2">
          <button
            type="button"
            onClick={() => setPage("main")}
            className="inline-flex items-center gap-1.5 text-[12px] font-medium px-1.5 py-1 rounded-[7px] hover:bg-[var(--kite-surface-hover)] cursor-pointer"
            style={{ color: "var(--kite-text-primary)" }}
          >
            <ArrowLeft className="w-3.5 h-3.5" />
            <span>{isEn ? "Bluetooth" : "蓝牙"}</span>
          </button>

          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={!controls.bluetooth || bluetoothDevices.loading}
              onClick={refreshBluetoothDevices}
              title={isEn ? "Refresh" : "刷新设备"}
              className="p-1.5 rounded-[7px] hover:bg-[var(--kite-surface-hover)] disabled:opacity-40 cursor-pointer"
              style={{ color: "var(--kite-text-secondary)" }}
            >
              <RefreshCw
                className={["w-3.5 h-3.5", bluetoothDevices.loading ? "animate-spin" : ""].join(" ")}
              />
            </button>
            <button
              type="button"
              disabled={!controls.bluetoothSupported}
              onClick={() => {
                const next = !controls.bluetooth;
                setSystemBluetooth(next);
                if (next) {
                  window.setTimeout(() => refreshBluetoothDevices(), 1000);
                }
              }}
              className="px-2.5 h-6 rounded-full text-[11px] font-medium transition-colors cursor-pointer disabled:opacity-40"
              style={{
                background: controls.bluetooth
                  ? "var(--kite-accent-solid)"
                  : "var(--kite-control-bg)",
                color: controls.bluetooth ? "#ffffff" : "var(--kite-text-secondary)",
              }}
            >
              {controls.bluetooth ? (isEn ? "On" : "已开") : isEn ? "Off" : "已关"}
            </button>
          </div>
        </div>

        {!controls.bluetooth ? (
          <div
            className="py-6 text-center rounded-[10px] space-y-2"
            style={{ background: "var(--kite-row-bg)" }}
          >
            <BluetoothOff
              className="w-6 h-6 mx-auto opacity-60"
              style={{ color: "var(--kite-text-muted)" }}
            />
            <div className="text-[12px]" style={{ color: "var(--kite-text-secondary)" }}>
              {isEn ? "Bluetooth is turned off" : "蓝牙已关闭"}
            </div>
            {controls.bluetoothSupported && (
              <button
                type="button"
                onClick={() => {
                  setSystemBluetooth(true);
                  window.setTimeout(() => refreshBluetoothDevices(), 1000);
                }}
                className="px-3 py-1 rounded-[7px] text-[11px] font-medium text-white cursor-pointer"
                style={{ background: "var(--kite-accent-solid)" }}
              >
                {isEn ? "Turn on Bluetooth" : "开启蓝牙"}
              </button>
            )}
          </div>
        ) : (
          <div className="max-h-[224px] overflow-y-auto kite-pinned-scroll space-y-1 pr-0.5">
            {bluetoothDevices.loading && bluetoothDevices.items.length === 0 ? (
              <div
                className="py-6 flex items-center justify-center gap-2 text-[12px]"
                style={{ color: "var(--kite-text-muted)" }}
              >
                <Loader2 className="w-4 h-4 animate-spin" />
                <span>{isEn ? "Loading paired devices..." : "正在读取已配对设备..."}</span>
              </div>
            ) : bluetoothDevices.items.length === 0 ? (
              <div
                className="py-6 text-center text-[12px]"
                style={{ color: "var(--kite-text-muted)" }}
              >
                {isEn ? "No paired Bluetooth devices" : "暂无已配对蓝牙设备"}
              </div>
            ) : (
              bluetoothDevices.items.map((dev) => (
                <div
                  key={dev.id}
                  className="flex items-center justify-between gap-2 px-2.5 py-2 rounded-[9px]"
                  style={{
                    background: dev.connected
                      ? "var(--kite-surface-hover)"
                      : "var(--kite-row-bg)",
                    border: dev.connected
                      ? "1px solid var(--kite-accent)"
                      : "var(--kite-border-width) solid var(--kite-border-soft)",
                  }}
                >
                  <div className="flex items-center gap-2 min-w-0">
                    <span
                      style={{
                        color: dev.connected
                          ? "var(--kite-accent)"
                          : "var(--kite-text-secondary)",
                      }}
                    >
                      <BluetoothKindIcon kind={dev.kind} />
                    </span>
                    <div className="min-w-0">
                      <div
                        className="text-[12px] font-medium truncate"
                        style={{ color: "var(--kite-text-primary)" }}
                      >
                        {dev.name}
                      </div>
                      <div
                        className="text-[10px] flex items-center gap-1"
                        style={{
                          color: dev.connected
                            ? "var(--kite-w-todo)"
                            : "var(--kite-text-muted)",
                        }}
                      >
                        <span
                          className="w-1.5 h-1.5 rounded-full"
                          style={{
                            background: dev.connected
                              ? "var(--kite-w-todo)"
                              : "var(--kite-text-muted)",
                            opacity: dev.connected ? 1 : 0.45,
                          }}
                        />
                        <span>
                          {dev.connected
                            ? isEn
                              ? "Connected"
                              : "已连接"
                            : isEn
                              ? "Paired"
                              : "已配对"}
                        </span>
                      </div>
                    </div>
                  </div>

                  <button
                    type="button"
                    onClick={() => openSystemSettings("bluetooth")}
                    title={
                      isEn
                        ? "Open Windows Bluetooth settings to connect/disconnect"
                        : "打开系统蓝牙管理以连接或断开"
                    }
                    className="inline-flex items-center gap-1 px-2 h-6 rounded-[6px] text-[10.5px] shrink-0 hover:bg-[var(--kite-surface-hover)] cursor-pointer"
                    style={{
                      background: "var(--kite-control-bg)",
                      color: "var(--kite-text-secondary)",
                    }}
                  >
                    <span>
                      {dev.connected
                        ? isEn
                          ? "Manage"
                          : "管理"
                        : isEn
                          ? "Connect"
                          : "连接"}
                    </span>
                    <ExternalLink className="w-2.5 h-2.5 opacity-75" />
                  </button>
                </div>
              ))
            )}
          </div>
        )}

        <button
          type="button"
          onClick={() => openSystemSettings("bluetooth")}
          className="w-full inline-flex items-center justify-center gap-1.5 h-7 rounded-[8px] text-[11px] hover:bg-[var(--kite-surface-hover)] cursor-pointer"
          style={{
            background: "var(--kite-control-bg)",
            color: "var(--kite-text-secondary)",
          }}
        >
          <Settings className="w-3 h-3 opacity-80" />
          <span>{isEn ? "Add Device / More Bluetooth Settings" : "添加新设备 / 更多蓝牙设置"}</span>
        </button>
      </div>
    );
  }

  // ===== 主控制中心视图 =====
  const VolumeIcon =
    controls.muted || controls.volume === 0
      ? VolumeX
      : controls.volume < 45
        ? Volume1
        : Volume2;

  const batteryStatusText = (() => {
    if (!controls.hasBattery) {
      return isEn ? "AC Power Connected" : "交流电源供电";
    }
    if (controls.batteryCharging) {
      return isEn ? "Charging" : "正在充电";
    }
    if (controls.batteryPlugged) {
      return controls.batteryPercent >= 99
        ? isEn
          ? "Fully Charged"
          : "已充满 · 已接电源"
        : isEn
          ? "Plugged in"
          : "已接通电源";
    }
    if (controls.batteryRemainingMin !== null) {
      return formatRemaining(controls.batteryRemainingMin, isEn);
    }
    return isEn ? "On Battery" : "使用电池供电";
  })();

  const connectedWifi = wifiNetworks.items.find((n) => n.connected);
  const wifiAvailable = controls.wifiSupported || controls.wifiConnected;
  const wifiConnected = controls.wifi && (controls.wifiConnected || Boolean(connectedWifi));
  const wifiSsid = controls.wifiSsid || connectedWifi?.ssid || null;
  const wifiSignal = controls.wifiConnected ? controls.wifiSignal : (connectedWifi?.signal ?? 0);
  const connectedBt = bluetoothDevices.items.find((d) => d.connected);

  const quickToggles = [
    {
      key: "wifi",
      label: "Wi-Fi",
      sub: wifiAvailable
        ? controls.wifi
          ? wifiConnected
            ? wifiSsid || (isEn ? "Connected" : "已连接")
            : isEn
              ? "Not connected"
              : "未连接"
          : isEn
            ? "Off"
            : "已关闭"
        : isEn
          ? "Unavailable"
          : "无无线网卡",
      active: wifiAvailable && wifiConnected,
      softActive: wifiAvailable && controls.wifi && !wifiConnected,
      disabled: !wifiAvailable,
      iconNode: !controls.wifi ? (
        <WifiOff className="w-3.5 h-3.5 shrink-0" />
      ) : wifiConnected ? (
        <WifiSignalIcon signal={wifiSignal} className="w-3.5 h-3.5 shrink-0" />
      ) : (
        <Wifi className="w-3.5 h-3.5 shrink-0" />
      ),
      onClick: () => setSystemWifi(!controls.wifi),
      onMore: openWifiPage,
      moreTitle: isEn ? "Manage Wi-Fi networks" : "管理与连接 Wi-Fi",
      isChevron: true,
    },
    {
      key: "bluetooth",
      label: isEn ? "Bluetooth" : "蓝牙",
      sub: controls.bluetoothSupported
        ? controls.bluetooth
          ? connectedBt?.name || (isEn ? "On" : "已开启")
          : isEn
            ? "Off"
            : "已关闭"
        : isEn
          ? "Unavailable"
          : "无蓝牙设备",
      active: controls.bluetoothSupported && controls.bluetooth,
      softActive: false,
      disabled: !controls.bluetoothSupported,
      iconNode: controls.bluetooth ? (
        <Bluetooth className="w-3.5 h-3.5 shrink-0" />
      ) : (
        <BluetoothOff className="w-3.5 h-3.5 shrink-0" />
      ),
      onClick: () => setSystemBluetooth(!controls.bluetooth),
      onMore: openBluetoothPage,
      moreTitle: isEn ? "Manage Bluetooth devices" : "查看已配对蓝牙设备",
      isChevron: true,
    },
    {
      key: "dnd",
      label: isEn ? "Kite DND" : "Kite 勿扰",
      sub: controls.dnd
        ? isEn
          ? "Muted alerts"
          : "静默提醒中"
        : isEn
          ? "Normal"
          : "正常提醒",
      active: controls.dnd,
      softActive: false,
      disabled: false,
      iconNode: <BellOff className="w-3.5 h-3.5 shrink-0" />,
      onClick: () => toggleLocalDnd(),
      onMore: () => openSystemSettings("notifications"),
      moreTitle: isEn ? "Open Windows Focus/Notification Settings" : "打开系统通知与勿扰设置",
      isChevron: false,
    },
    {
      key: "keepAwake",
      label: isEn ? "Keep Awake" : "屏幕常亮",
      sub: controls.keepAwake
        ? isEn
          ? "Active"
          : "防息屏开启"
        : isEn
          ? "System default"
          : "跟随系统",
      active: controls.keepAwake,
      softActive: false,
      disabled: false,
      iconNode: <Monitor className="w-3.5 h-3.5 shrink-0" />,
      onClick: () => setSystemKeepAwake(!controls.keepAwake),
      onMore: () => openSystemSettings("battery"),
      moreTitle: isEn ? "Open Power & Sleep Settings" : "打开电源与睡眠设置",
      isChevron: false,
    },
  ];

  return (
    <div className="space-y-2.5">
      {/* 2x2 快捷开关矩阵（Wi-Fi / 蓝牙右侧带 > 展开二级页） */}
      <div className="grid grid-cols-2 gap-1.5">
        {quickToggles.map((item) => {
          const {
            key,
            label,
            sub,
            active,
            softActive,
            disabled,
            iconNode,
            onClick,
            onMore,
            moreTitle,
            isChevron,
          } = item;
          return (
            <div
              key={key}
              className="flex items-stretch rounded-[9px] overflow-hidden transition-colors"
              style={{
                background: active
                  ? "var(--kite-accent-solid)"
                  : softActive
                    ? "var(--kite-accent-soft)"
                    : "var(--kite-control-bg)",
                border: softActive
                  ? "var(--kite-border-width) solid var(--kite-accent-border)"
                  : "var(--kite-border-width) solid var(--kite-border-soft)",
                opacity: disabled ? 0.52 : 1,
              }}
            >
              <button
                type="button"
                disabled={disabled}
                onClick={onClick}
                className="flex-1 min-w-0 flex items-center gap-2 px-2 py-1.5 text-left cursor-pointer disabled:cursor-not-allowed"
                style={{
                  color: active ? "#ffffff" : "var(--kite-text-primary)",
                }}
              >
                <span
                  className="inline-flex items-center shrink-0"
                  style={{
                    color: active
                      ? "#ffffff"
                      : softActive
                        ? "var(--kite-accent)"
                        : "var(--kite-text-primary)",
                  }}
                >
                  {iconNode}
                </span>
                <div className="min-w-0 flex-1 leading-tight">
                  <div className="text-[11px] font-medium truncate">{label}</div>
                  <div
                    className="text-[10px] truncate mt-0.5"
                    style={{
                      color: active ? "rgba(255,255,255,0.84)" : "var(--kite-text-muted)",
                    }}
                  >
                    {sub}
                  </div>
                </div>
              </button>
              <button
                type="button"
                disabled={disabled}
                title={moreTitle}
                onClick={onMore}
                className="px-2 flex items-center justify-center transition-colors hover:bg-black/10 cursor-pointer disabled:cursor-not-allowed"
                style={{
                  borderLeft: active
                    ? "1px solid rgba(255,255,255,0.18)"
                    : "1px solid var(--kite-border-soft)",
                  color: active ? "rgba(255,255,255,0.9)" : "var(--kite-text-muted)",
                }}
              >
                {isChevron ? (
                  <ChevronRight className="w-3.5 h-3.5" />
                ) : (
                  <ExternalLink className="w-3 h-3" />
                )}
              </button>
            </div>
          );
        })}
      </div>

      {/* 屏幕亮度与系统音量滑块 */}
      <div
        className="space-y-2.5 px-2.5 py-2.5 rounded-[10px]"
        style={{
          background: "var(--kite-row-bg)",
          border: "var(--kite-border-width) solid var(--kite-border-soft)",
        }}
      >
        <div
          ref={brightnessRowRef}
          title={
            controls.brightnessSupported
              ? isEn
                ? "Brightness (scroll to adjust)"
                : "屏幕亮度（支持滚轮调节）"
              : isEn
                ? "Brightness control unavailable"
                : "当前显示器不支持调节亮度"
          }
          className="flex items-center gap-2"
        >
          <button
            type="button"
            title={isEn ? "Display Settings" : "打开显示设置"}
            onClick={() => openSystemSettings("display")}
            className="p-1 rounded hover:bg-[var(--kite-surface-hover)] shrink-0 cursor-pointer"
            style={{ color: "var(--kite-text-secondary)" }}
          >
            <Sun className="w-3.5 h-3.5" />
          </button>
          <input
            type="range"
            min={0}
            max={100}
            disabled={!controls.brightnessSupported}
            value={controls.brightness}
            onChange={(e) => setSystemBrightness(Number(e.target.value))}
            aria-label={isEn ? "Screen brightness (scroll to adjust)" : "屏幕亮度（支持滚轮调节）"}
            className="flex-1 accent-[var(--kite-accent)] h-1.5 disabled:opacity-40 cursor-pointer"
          />
          <span
            className="kite-tabular text-[11px] w-8 text-right shrink-0"
            style={{ color: "var(--kite-text-secondary)" }}
          >
            {controls.brightnessSupported ? `${controls.brightness}%` : "—"}
          </span>
        </div>

        <div
          ref={volumeRowRef}
          title={isEn ? "System Volume (scroll to adjust)" : "系统音量（支持滚轮调节）"}
          className="flex items-center gap-2"
        >
          <button
            type="button"
            title={
              controls.muted
                ? isEn
                  ? "Unmute"
                  : "取消静音"
                : isEn
                  ? "Mute"
                  : "静音"
            }
            onClick={toggleSystemMute}
            className="p-1 rounded hover:bg-[var(--kite-surface-hover)] shrink-0 cursor-pointer"
            style={{
              color:
                controls.muted || controls.volume === 0
                  ? "var(--kite-w-pomodoro)"
                  : "var(--kite-text-secondary)",
            }}
          >
            <VolumeIcon className="w-3.5 h-3.5" />
          </button>
          <input
            type="range"
            min={0}
            max={100}
            value={controls.muted ? 0 : controls.volume}
            onChange={(e) => setSystemVolume(Number(e.target.value))}
            aria-label={isEn ? "System volume (scroll to adjust)" : "系统音量（支持滚轮调节）"}
            className="flex-1 accent-[var(--kite-accent)] h-1.5 cursor-pointer"
          />
          <span
            className="kite-tabular text-[11px] w-8 text-right shrink-0"
            style={{ color: "var(--kite-text-secondary)" }}
          >
            {controls.muted ? "0%" : `${controls.volume}%`}
          </span>
        </div>
      </div>

      {/* 电池与电源状态卡片 */}
      <button
        type="button"
        onClick={() => openSystemSettings("battery")}
        className="w-full text-left px-2.5 py-2 rounded-[10px] transition-colors hover:bg-[var(--kite-surface-hover)] cursor-pointer"
        style={{
          background: "var(--kite-row-bg)",
          border: "var(--kite-border-width) solid var(--kite-border-soft)",
        }}
      >
        <div className="flex items-center justify-between gap-2">
          <span className="inline-flex items-center gap-2 min-w-0">
            {controls.hasBattery ? (
              <BatteryIcon
                percent={controls.batteryPercent}
                charging={controls.batteryCharging}
                saver={controls.batterySaver}
                className="w-4 h-4 shrink-0"
              />
            ) : (
              <Plug className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--kite-w-todo)" }} />
            )}
            <span
              className="text-[12px] font-medium truncate"
              style={{ color: "var(--kite-text-primary)" }}
            >
              {controls.hasBattery
                ? `${controls.batteryPercent}% · ${batteryStatusText}`
                : batteryStatusText}
            </span>
          </span>
          {controls.batterySaver && (
            <span
              className="inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-full text-[10px] font-medium text-white shrink-0"
              style={{ background: "var(--kite-w-clipboard)" }}
            >
              <Zap className="w-2.5 h-2.5" />
              {isEn ? "Saver" : "省电"}
            </span>
          )}
        </div>
        {controls.hasBattery && (
          <div
            className="mt-1.5 h-[5px] w-full rounded-full overflow-hidden"
            style={{ background: "var(--kite-tick-track-bg)" }}
          >
            <div
              className="h-full rounded-full transition-all"
              style={{
                width: `${Math.min(100, Math.max(0, controls.batteryPercent))}%`,
                background:
                  controls.batteryPercent <= 15
                    ? "var(--kite-w-pomodoro)"
                    : controls.batterySaver
                      ? "var(--kite-w-clipboard)"
                      : "var(--kite-w-todo)",
              }}
            />
          </div>
        )}
      </button>

      {/* 底部快捷系统设置直达 */}
      <div className="flex items-center justify-between gap-1 pt-0.5">
        {(
          [
            { target: "sound", label: isEn ? "Sound" : "声音" },
            { target: "notifications", label: isEn ? "Focus / Alerts" : "系统勿扰" },
            { target: "wifi", label: isEn ? "Network" : "网络" },
            { target: "battery", label: isEn ? "Power" : "电源" },
          ] as const
        ).map((link) => (
          <button
            key={link.target}
            type="button"
            onClick={() => openSystemSettings(link.target)}
            className="flex-1 inline-flex items-center justify-center gap-1 h-7 px-1.5 rounded-[7px] text-[10.5px] transition-colors hover:bg-[var(--kite-surface-hover)] cursor-pointer"
            style={{
              background: "var(--kite-control-bg)",
              color: "var(--kite-text-secondary)",
            }}
          >
            <Settings className="w-2.5 h-2.5 shrink-0 opacity-75" />
            <span className="truncate">{link.label}</span>
          </button>
        ))}
      </div>
    </div>
  );
};
