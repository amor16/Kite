import React, { useEffect, useMemo, useRef, useState } from "react";
import { motion } from "motion/react";
import {
  ChevronDown,
  Disc3,
  ExternalLink,
  Info,
  Music2,
  Pause,
  Play,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Volume2,
  VolumeX,
} from "lucide-react";
import {
  cycleMusicRepeat,
  openMusicGuideUrl,
  openMusicSource,
  seekMusic,
  selectMusicApp,
  selectMusicSession,
  sendMusicCommand,
  setMusicVolume,
  toggleMusicMute,
  toggleMusicShuffle,
  useWidgetDataStore,
} from "../../stores/useWidgetDataStore";
import { usePrefsStore } from "../../stores/usePrefsStore";
import { formatMmSs } from "./WidgetGlyph";

const MEDIA_APP_RE =
  /qq\s*音乐|qqmusic|网易云|cloudmusic|netease|spotify|酷狗|kugou|酷我|kuwo|汽水音乐|sodamusic|apple\s*music|itunes|波点|bodian|千千音乐|qianqian|咪咕音乐|migu|foobar2000|aimp|musicbee|potplayer|vlc\s*media|windows\s*media\s*player|wmplayer|媒体播放器|zune\s*music/i;
const NETEASE_APP_RE = /网易云|cloudmusic|netease/i;
const JUNK_APP_RE = /卸载|uninstall|听歌识曲|识曲|修复|repair/i;
const BETTERNCM_URL = "https://github.com/std-microblock/BetterNCM-Installer";
const INFLINK_URL = "https://github.com/apoint123/inflink-rs";
const CAPSULE_TEXT_BUDGET_EM = 9.8;
const SEP_WIDTH_EM = 0.65;

/** 按中英文大致等宽比例估算文本渲染宽度（单位：em，1 个中文字符 ≈ 1.0）。 */
function estimateTextEm(text: string): number {
  let sum = 0;
  for (const ch of text) {
    const code = ch.codePointAt(0) ?? 0;
    if (code <= 0x7f) {
      sum += ch === " " ? 0.3 : /[iljtfr.,:;!|()[\]]/.test(ch) ? 0.32 : /[MWmw]/.test(ch) ? 0.85 : 0.56;
    } else if (code >= 0x2000 && code <= 0x206f) {
      sum += 0.55;
    } else {
      sum += 1.0;
    }
  }
  return sum;
}

export const MusicCapsule: React.FC<{
  active?: boolean;
  onClick?: () => void;
  onMouseDown?: (e: React.MouseEvent) => void;
}> = ({ active, onClick, onMouseDown }) => {
  const { resolvedLocale } = usePrefsStore();
  const { music } = useWidgetDataStore();
  const [hovered, setHovered] = useState(false);
  const isEn = resolvedLocale === "en";
  const hasDisplay = music.hasSession || music.isCached || Boolean(music.title);
  const canPlay =
    music.hasSession || Boolean(music.sourceAppPath || music.sourceLabel || music.isCached);
  const label = music.title
    ? music.title
    : music.sourceLabel
      ? music.sourceLabel
      : music.hasSession
        ? isEn
          ? "Playing"
          : "正在播放"
        : isEn
          ? "Music"
          : "暂无播放";
  const artistRaw = music.title ? music.artist.trim() : "";

  const displayLayout = useMemo(() => {
    const titleEm = estimateTextEm(label);
    if (!artistRaw) {
      return {
        scrollTitle: titleEm > CAPSULE_TEXT_BUDGET_EM - 0.1,
        titleMaxEm: CAPSULE_TEXT_BUDGET_EM,
        showArtist: false,
        artistMaxEm: 0,
      };
    }

    const artistEm = estimateTextEm(artistRaw);
    const totalEm = titleEm + SEP_WIDTH_EM + artistEm;
    if (totalEm <= CAPSULE_TEXT_BUDGET_EM - 0.15) {
      // 完整放得下：不滚动、不省略，整体居中
      return {
        scrollTitle: false,
        titleMaxEm: titleEm + 0.15,
        showArtist: true,
        artistMaxEm: artistEm + 0.15,
      };
    }

    // 超出总槽位：动态把短歌名腾出来的空间全部让给歌手，同时歌名和歌手各自有合理下限
    const usableEm = CAPSULE_TEXT_BUDGET_EM - SEP_WIDTH_EM;
    let titleAlloc: number;
    let artistAlloc: number;
    if (titleEm <= 5.2) {
      // 歌名较短：完整展示歌名，剩余空间全给歌手（避免“XX-XX…”）
      titleAlloc = titleEm + 0.1;
      artistAlloc = Math.max(2.0, usableEm - titleAlloc);
    } else if (artistEm <= 3.6) {
      // 歌手较短：尽量完整保留歌手，剩余空间全给歌名滚动
      artistAlloc = artistEm + 0.1;
      titleAlloc = Math.max(4.5, usableEm - artistAlloc);
    } else {
      // 两者都长：歌名约 5.6em 滚动，歌手保留约 3.55em 省略
      titleAlloc = 5.6;
      artistAlloc = usableEm - titleAlloc;
    }

    return {
      scrollTitle: titleEm > titleAlloc + 0.05,
      titleMaxEm: titleAlloc,
      showArtist: true,
      artistMaxEm: artistAlloc,
    };
  }, [label, artistRaw]);
  const titleChars = Array.from(label).length;

  if (!hasDisplay) {
    return (
      <button
        type="button"
        onMouseDown={onMouseDown}
        onClick={onClick}
        className={[
          "kite-island-pill gap-1.5",
          active ? "kite-island-pill--active" : "",
        ].join(" ")}
        style={{
          borderColor: active ? "var(--kite-w-music)" : undefined,
        }}
      >
        <Disc3 className="w-4 h-4 shrink-0" style={{ color: "var(--kite-w-music)" }} />
        <span className="text-[12.5px] font-medium" style={{ color: "var(--kite-text-secondary)" }}>
          {isEn ? "Music" : "音乐"}
        </span>
      </button>
    );
  }

  return (
    <div
      onMouseDown={onMouseDown}
      onClick={onClick}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      className={[
        "kite-island-pill relative overflow-hidden gap-2 min-w-[144px]",
        active ? "kite-island-pill--active" : "",
      ].join(" ")}
      style={{
        paddingLeft: 6,
        paddingRight: 42,
        borderColor: active || hovered ? "var(--kite-w-music)" : undefined,
        boxShadow: active
          ? "0 0 0 1px var(--kite-w-music), 0 0 18px rgba(139, 92, 246, 0.35)"
          : hovered
            ? "0 0 14px rgba(139, 92, 246, 0.22)"
            : undefined,
        transition: "border-color 180ms ease, box-shadow 180ms ease",
      }}
    >
      {/* 左侧专辑封面：悬停时始终保持清晰显示，点击打开浮窗 */}
      <div
        className="relative z-10 shrink-0 transition-transform duration-150 hover:scale-105"
        title={isEn ? "Open player card" : "点击展开音乐浮窗"}
      >
        {music.coverUrl ? (
          <img
            src={music.coverUrl}
            alt=""
            draggable={false}
            className="w-7 h-7 rounded-full object-cover shrink-0"
          />
        ) : (
          <div
            className="w-7 h-7 rounded-full flex items-center justify-center text-white shrink-0"
            style={{ background: "var(--kite-w-music-grad)" }}
          >
            <Disc3 className={["w-4 h-4", music.isPlaying ? "animate-spin" : ""].join(" ")} />
          </div>
        )}
      </div>

      {/* 歌名 + 波形条（悬停时丝滑退场，为播控让位） */}
      <motion.div
        initial={false}
        animate={
          hovered
            ? { opacity: 0, scale: 0.92, filter: "blur(2px)" }
            : { opacity: 1, scale: 1, filter: "blur(0px)" }
        }
        transition={
          hovered
            ? { duration: 0.14, ease: [0.4, 0, 1, 1] }
            : { duration: 0.18, delay: 0.04, ease: [0.22, 1, 0.36, 1] }
        }
        className="flex items-center gap-2 min-w-0 pointer-events-none"
      >
        <div
          className="flex items-center justify-center text-[12px] font-medium shrink-0 overflow-hidden"
          style={{
            width: `${CAPSULE_TEXT_BUDGET_EM}em`,
            color: music.hasSession ? "var(--kite-text-primary)" : "var(--kite-text-secondary)",
          }}
        >
          {displayLayout.scrollTitle ? (
            <div
              className="kite-marquee-viewport shrink-0"
              style={{ width: `${displayLayout.titleMaxEm.toFixed(2)}em` }}
            >
              <div
                className="kite-marquee-track"
                style={{
                  animationDuration: `${Math.max(6, titleChars * 0.85).toFixed(2)}s`,
                  animationPlayState: hovered ? "paused" : "running",
                }}
              >
                <span className="kite-marquee-copy">{label}</span>
                <span className="kite-marquee-copy" aria-hidden>
                  {label}
                </span>
              </div>
            </div>
          ) : (
            <span className="whitespace-nowrap shrink-0">{label}</span>
          )}
          {displayLayout.showArtist && (
            <>
              <span
                className="shrink-0 text-center text-[11px] opacity-55"
                style={{
                  width: `${SEP_WIDTH_EM}em`,
                  color: "var(--kite-text-secondary)",
                }}
              >
                -
              </span>
              <span
                className="truncate whitespace-nowrap text-[11.2px] font-normal opacity-80"
                style={{
                  maxWidth: `${displayLayout.artistMaxEm.toFixed(2)}em`,
                  color: "var(--kite-text-secondary)",
                }}
              >
                {artistRaw}
              </span>
            </>
          )}
        </div>

        <div className="flex items-end gap-[2px] h-3 shrink-0" aria-hidden>
          {[0, 120, 240].map((delay, idx) => (
            <span
              key={idx}
              className={[
                "kite-wave-bar h-3",
                music.isPlaying ? "kite-wave-bar--playing" : "",
              ].join(" ")}
              style={{
                background: "var(--kite-w-music)",
                animationDelay: `${delay}ms`,
                transform: music.isPlaying ? undefined : "scaleY(0.38)",
                opacity: music.hasSession ? 1 : 0.65,
              }}
            />
          ))}
        </div>
      </motion.div>

      {/* 上一曲：悬停时在封面右侧区域中心向左伸展，移出时迅速收拢 */}
      <button
        type="button"
        disabled={!music.hasSession}
        title={isEn ? "Previous" : "上一曲"}
        aria-label={isEn ? "Previous" : "上一曲"}
        onMouseDown={(e) => e.stopPropagation()}
        onClick={(e) => {
          e.stopPropagation();
          sendMusicCommand("prev");
        }}
        className="absolute top-1/2 flex items-center justify-center w-6 h-6 rounded-full cursor-pointer hover:bg-[var(--kite-surface-hover)] disabled:opacity-35 disabled:cursor-default"
        style={{
          left: hovered ? "calc(50% - 15px)" : "calc(50% + 17px)",
          opacity: hovered ? (music.hasSession ? 1 : 0.35) : 0,
          transform: `translate(-50%, -50%) scale(${hovered ? 1 : 0.45})`,
          background: "var(--kite-control-bg)",
          color: "var(--kite-text-primary)",
          pointerEvents: hovered ? "auto" : "none",
          transition: hovered
            ? "left 280ms cubic-bezier(0.22, 1.35, 0.36, 1) 60ms, transform 280ms cubic-bezier(0.22, 1.35, 0.36, 1) 60ms, opacity 180ms ease 60ms, background-color 140ms ease"
            : "left 140ms cubic-bezier(0.4, 0, 1, 1), transform 140ms cubic-bezier(0.4, 0, 1, 1), opacity 110ms ease",
        }}
      >
        <SkipBack className="w-3 h-3" />
      </button>

      {/* 下一曲：悬停时在封面右侧区域中心向右伸展，移出时迅速收拢 */}
      <button
        type="button"
        disabled={!music.hasSession}
        title={isEn ? "Next" : "下一曲"}
        aria-label={isEn ? "Next" : "下一曲"}
        onMouseDown={(e) => e.stopPropagation()}
        onClick={(e) => {
          e.stopPropagation();
          sendMusicCommand("next");
        }}
        className="absolute top-1/2 flex items-center justify-center w-6 h-6 rounded-full cursor-pointer hover:bg-[var(--kite-surface-hover)] disabled:opacity-35 disabled:cursor-default"
        style={{
          left: hovered ? "calc(50% + 49px)" : "calc(50% + 17px)",
          opacity: hovered ? (music.hasSession ? 1 : 0.35) : 0,
          transform: `translate(-50%, -50%) scale(${hovered ? 1 : 0.45})`,
          background: "var(--kite-control-bg)",
          color: "var(--kite-text-primary)",
          pointerEvents: hovered ? "auto" : "none",
          transition: hovered
            ? "left 280ms cubic-bezier(0.22, 1.35, 0.36, 1) 60ms, transform 280ms cubic-bezier(0.22, 1.35, 0.36, 1) 60ms, opacity 180ms ease 60ms, background-color 140ms ease"
            : "left 140ms cubic-bezier(0.4, 0, 1, 1), transform 140ms cubic-bezier(0.4, 0, 1, 1), opacity 110ms ease",
        }}
      >
        <SkipForward className="w-3 h-3" />
      </button>

      {/* 播放/暂停按钮：悬停时向左滚转至封面右侧区域中心，移出时迅速滚回右侧原位 */}
      <button
        type="button"
        disabled={!canPlay}
        title={
          music.hasSession
            ? music.isPlaying
              ? isEn
                ? "Pause"
                : "暂停"
              : isEn
                ? "Play"
                : "播放"
            : music.sourceLabel
              ? isEn
                ? `Launch ${music.sourceLabel} & Play`
                : `启动${music.sourceLabel}并播放`
              : isEn
                ? "Play"
                : "播放"
        }
        onMouseDown={(e) => e.stopPropagation()}
        onClick={(e) => {
          e.stopPropagation();
          sendMusicCommand("play_pause");
        }}
        className="absolute top-1/2 flex items-center justify-center w-7 h-7 rounded-full cursor-pointer disabled:opacity-45"
        style={{
          left: hovered ? "calc(50% + 17px)" : "calc(100% - 20px)",
          transform: `translate(-50%, -50%) rotate(${hovered ? -360 : 0}deg) scale(${hovered ? 1.08 : 1})`,
          backgroundColor: hovered ? "var(--kite-w-music)" : "var(--kite-control-bg)",
          color: hovered ? "#ffffff" : "var(--kite-text-primary)",
          transition: hovered
            ? "left 340ms cubic-bezier(0.22, 1, 0.36, 1), transform 400ms cubic-bezier(0.22, 1, 0.36, 1), background-color 180ms ease, color 140ms ease"
            : "left 200ms cubic-bezier(0.32, 0.72, 0, 1), transform 220ms cubic-bezier(0.32, 0.72, 0, 1), background-color 140ms ease, color 120ms ease",
        }}
      >
        {music.isPlaying ? (
          <Pause className="w-3 h-3" />
        ) : (
          <Play className="w-3 h-3 translate-x-[0.5px]" />
        )}
      </button>
    </div>
  );
};

export const MusicBody: React.FC<{ compact?: boolean }> = ({ compact }) => {
  const { resolvedLocale } = usePrefsStore();
  const { music, availableApps } = useWidgetDataStore();
  const isEn = resolvedLocale === "en";
  const [sourceOpen, setSourceOpen] = useState(false);
  const [neteaseNoticeApp, setNeteaseNoticeApp] = useState<{
    id?: string;
    name: string;
    path: string;
  } | null>(null);
  const [launching, setLaunching] = useState(false);
  const [seekingSec, setSeekingSec] = useState<number | null>(null);
  const [smoothOffset, setSmoothOffset] = useState(0);

  const sourceMenuRef = useRef<HTMLDivElement | null>(null);
  const volumeRowRef = useRef<HTMLDivElement | null>(null);
  const launchTimerRef = useRef<number | null>(null);
  const musicRef = useRef(music);
  musicRef.current = music;

  useEffect(() => {
    if ((music.hasSession || music.launchStatus === "no_smtc") && launching) {
      setLaunching(false);
      if (launchTimerRef.current !== null) {
        window.clearTimeout(launchTimerRef.current);
        launchTimerRef.current = null;
      }
    }
  }, [music.hasSession, music.launchStatus, launching]);

  useEffect(() => {
    return () => {
      if (launchTimerRef.current !== null) {
        window.clearTimeout(launchTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    if (!sourceOpen) return;
    const onDocDown = (e: MouseEvent) => {
      if (sourceMenuRef.current && !sourceMenuRef.current.contains(e.target as Node)) {
        setSourceOpen(false);
      }
    };
    window.addEventListener("mousedown", onDocDown);
    return () => window.removeEventListener("mousedown", onDocDown);
  }, [sourceOpen]);

  useEffect(() => {
    const el = volumeRowRef.current;
    if (!el) return;
    const WHEEL_STEP = 5;

    const handleVolumeWheel = (e: WheelEvent) => {
      if (e.deltaY === 0) return;
      e.preventDefault();
      e.stopPropagation();
      const cur = musicRef.current;
      const delta = e.deltaY < 0 ? WHEEL_STEP : -WHEEL_STEP;
      const base = cur.muted ? 0 : cur.volume;
      const next = Math.max(0, Math.min(100, base + delta));
      if (next !== base || (cur.muted && delta > 0)) {
        setMusicVolume(next);
      }
    };

    el.addEventListener("wheel", handleVolumeWheel, { passive: false });
    return () => {
      el.removeEventListener("wheel", handleVolumeWheel);
    };
  }, [compact]);

  // 每收到一次 Rust 推送的新 positionSec 就重置平滑增量
  useEffect(() => {
    setSmoothOffset(0);
  }, [music.positionSec, music.activeSessionId, music.title]);

  useEffect(() => {
    if (!music.isPlaying || !music.hasSession || seekingSec !== null) return;
    const t = window.setInterval(() => {
      setSmoothOffset((s) => s + 1);
    }, 1000);
    return () => window.clearInterval(t);
  }, [music.isPlaying, music.hasSession, seekingSec]);

  const musicApps = useMemo(() => {
    const seen = new Set<string>();
    const list = availableApps.filter((app) => {
      const name = app.name?.trim() ?? "";
      if (!name || !app.path || JUNK_APP_RE.test(name)) return false;
      if (!MEDIA_APP_RE.test(name) && !MEDIA_APP_RE.test(app.path)) return false;
      const dedupKey = name.toLowerCase();
      if (seen.has(dedupKey)) return false;
      seen.add(dedupKey);
      return true;
    });
    return list.sort((a, b) => a.name.localeCompare(b.name, "zh-Hans-CN"));
  }, [availableApps]);

  const activeSession =
    music.sessions.find((s) => s.id === music.activeSessionId) ?? music.sessions[0];
  const currentSourceLabel =
    activeSession?.label || music.sourceLabel || (isEn ? "Select Source" : "选择播放源");
  const hasDisplayTrack = music.hasSession || Boolean(music.title);
  const canLaunchOrPlay =
    music.hasSession || Boolean(music.sourceAppPath || music.sourceLabel || music.isCached);

  const livePos =
    music.durationSec > 0
      ? Math.min(music.durationSec, music.positionSec + smoothOffset)
      : music.positionSec + smoothOffset;
  const displayPos = seekingSec ?? livePos;
  const maxDur = Math.max(1, music.durationSec);
  const pct = music.durationSec > 0 ? Math.min(100, Math.max(0, (displayPos / maxDur) * 100)) : 0;

  const VolumeIcon = music.muted || music.volume === 0 ? VolumeX : Volume2;
  const RepeatIcon = music.repeatMode === "track" ? Repeat1 : Repeat;

  const resolveSessionIcon = (session: { id: string; label: string; iconUrl?: string | null }) => {
    if (session.iconUrl) return session.iconUrl;
    const lbl = session.label.trim().toLowerCase();
    const idTail = (session.id.split(/[\\/!]/).pop() ?? session.id)
      .replace(/\.exe$/i, "")
      .toLowerCase();
    const matched = availableApps.find((app) => {
      const nameLow = app.name.trim().toLowerCase();
      const pathLow = app.path.toLowerCase();
      return (
        (lbl && (nameLow === lbl || nameLow.includes(lbl) || lbl.includes(nameLow))) ||
        (idTail && pathLow.includes(idTail))
      );
    });
    return matched?.iconUrl ?? null;
  };

  const handleOpenSource = () => {
    if (!canLaunchOrPlay) {
      setSourceOpen(true);
      return;
    }
    openMusicSource();
  };

  const handlePlayClick = () => {
    if (music.hasSession) {
      sendMusicCommand("play_pause");
      return;
    }
    if (!canLaunchOrPlay) {
      setSourceOpen(true);
      return;
    }
    setLaunching(true);
    if (launchTimerRef.current !== null) {
      window.clearTimeout(launchTimerRef.current);
    }
    launchTimerRef.current = window.setTimeout(() => {
      setLaunching(false);
      launchTimerRef.current = null;
    }, 6000);
    sendMusicCommand("play_pause");
  };

  const isStarting = !music.hasSession && (launching || music.launchStatus === "starting");
  const isNoSmtc = !music.hasSession && !isStarting && music.launchStatus === "no_smtc";

  const statusText = isStarting
    ? isEn
      ? `Starting ${music.sourceLabel || "player"}…`
      : `正在启动${music.sourceLabel || "播放器"}…`
    : isNoSmtc
      ? isEn
        ? "No SMTC Session"
        : "未检测到 SMTC"
      : music.hasSession
        ? "SMTC"
        : hasDisplayTrack
          ? isEn
            ? "Last Played"
            : "上次播放"
          : music.sourceLabel
            ? isEn
              ? "Ready to Launch"
              : "点击播放启动"
            : isEn
              ? "No Active Media"
              : "无活跃播放";

  return (
    <div className="relative">
      {/* 顶部音源指示与多音源/已加载应用下拉切换 */}
      <div className="flex items-center justify-between mb-2">
        <span className="text-[11px] truncate pr-2" style={{ color: "var(--kite-text-muted)" }}>
          {statusText}
        </span>
        <div className="relative shrink-0" ref={sourceMenuRef}>
          <button
            type="button"
            onClick={() => setSourceOpen((v) => !v)}
            className="inline-flex items-center gap-1 h-6 px-2 rounded-[7px] text-[11px] transition-colors hover:bg-[var(--kite-surface-hover)]"
            style={{
              background: "var(--kite-control-bg)",
              color: "var(--kite-text-primary)",
              border: "var(--kite-border-width) solid var(--kite-border-soft)",
            }}
          >
            <span className="max-w-[104px] truncate">{currentSourceLabel}</span>
            <ChevronDown className="w-3 h-3 shrink-0" />
          </button>
          {sourceOpen && (
            <div className="kite-popover absolute right-0 top-7 w-[176px] p-1.5 z-30 flex flex-col gap-1">
              {music.sessions.length > 0 && (
                <div>
                  <div className="flex flex-wrap items-center gap-1.5 px-1 py-1">
                    {music.sessions.map((s) => {
                      const isActive = s.id === activeSession?.id;
                      const iconUrl = resolveSessionIcon(s);
                      return (
                        <button
                          key={s.id}
                          type="button"
                          title={s.label}
                          aria-label={s.label}
                          aria-pressed={isActive}
                          onClick={() => {
                            selectMusicSession(s.id);
                            setSourceOpen(false);
                          }}
                          className="relative w-8 h-8 rounded-[9px] flex items-center justify-center transition-all hover:bg-[var(--kite-surface-hover)] cursor-pointer"
                          style={{
                            background: isActive
                              ? "rgba(139, 92, 246, 0.14)"
                              : "var(--kite-control-bg)",
                            border: isActive
                              ? "1.5px solid var(--kite-w-music)"
                              : "var(--kite-border-width) solid var(--kite-border-soft)",
                            boxShadow: isActive ? "0 0 0 1px var(--kite-w-music)" : undefined,
                          }}
                        >
                          {iconUrl ? (
                            <img
                              src={iconUrl}
                              alt=""
                              draggable={false}
                              className="w-5 h-5 rounded-[4px] object-contain pointer-events-none"
                            />
                          ) : (
                            <Disc3
                              className="w-4 h-4 pointer-events-none"
                              style={{
                                color: isActive ? "var(--kite-w-music)" : "var(--kite-text-secondary)",
                              }}
                            />
                          )}
                          {s.isPlaying && (
                            <span
                              className="absolute bottom-0.5 right-0.5 w-1.5 h-1.5 rounded-full"
                              style={{ background: "var(--kite-w-music)" }}
                            />
                          )}
                        </button>
                      );
                    })}
                  </div>
                  <div
                    className="my-1 h-px"
                    style={{ background: "var(--kite-border-soft)" }}
                  />
                </div>
              )}

              <div
                className="px-1.5 py-0.5 text-[10px]"
                style={{ color: "var(--kite-text-muted)" }}
              >
                {isEn ? "Music Players" : "音乐播放器"}
              </div>
              <div className="max-h-[168px] overflow-y-auto pr-0.5 flex flex-col gap-0.5">
                {musicApps.length === 0 ? (
                  <div
                    className="px-2 py-2.5 text-center text-[11px]"
                    style={{ color: "var(--kite-text-muted)" }}
                  >
                    {availableApps.length === 0
                      ? isEn
                        ? "Scanning apps…"
                        : "正在扫描应用…"
                      : isEn
                        ? "No music apps found"
                        : "未检测到常见音乐软件"}
                  </div>
                ) : (
                  musicApps.map((app) => {
                    const selected =
                      (!music.hasSession && music.sourceAppPath === app.path) ||
                      (!music.hasSession && !music.sourceAppPath && music.sourceLabel === app.name);
                    return (
                      <button
                        key={app.id || app.path}
                        type="button"
                        onClick={() => {
                          const isNetease =
                            NETEASE_APP_RE.test(app.name) || NETEASE_APP_RE.test(app.path);
                          const hasNeteaseSmtc = music.sessions.some(
                            (s) => NETEASE_APP_RE.test(s.id) || NETEASE_APP_RE.test(s.label),
                          );
                          setSourceOpen(false);
                          if (isNetease && !hasNeteaseSmtc) {
                            setNeteaseNoticeApp(app);
                            return;
                          }
                          setNeteaseNoticeApp(null);
                          setLaunching(true);
                          if (launchTimerRef.current !== null) {
                            window.clearTimeout(launchTimerRef.current);
                          }
                          launchTimerRef.current = window.setTimeout(() => {
                            setLaunching(false);
                            launchTimerRef.current = null;
                          }, 6000);
                          selectMusicApp(app);
                        }}
                        className="w-full flex items-center gap-2 px-1.5 py-1 rounded-[7px] text-[11px] text-left hover:bg-[var(--kite-surface-hover)]"
                        style={{ color: "var(--kite-text-primary)" }}
                      >
                        {app.iconUrl ? (
                          <img
                            src={app.iconUrl}
                            alt=""
                            draggable={false}
                            className="w-4 h-4 rounded-[3px] shrink-0 object-contain"
                          />
                        ) : (
                          <Music2
                            className="w-3.5 h-3.5 shrink-0"
                            style={{ color: "var(--kite-w-music)" }}
                          />
                        )}
                        <span className="truncate flex-1">{app.name}</span>
                        {selected && <span style={{ color: "var(--kite-w-music)" }}>✓</span>}
                      </button>
                    );
                  })
                )}
              </div>
            </div>
          )}
        </div>
      </div>

      {/* 网易云音乐未检测到 SMTC 时的轻量提示（点到为止） */}
      {neteaseNoticeApp && (
        <div
          className="mb-2 p-2 rounded-[10px] space-y-1.5 text-[10.5px] leading-snug"
          style={{
            background: "var(--kite-control-bg)",
            border: "var(--kite-border-width) solid var(--kite-border-soft)",
            color: "var(--kite-text-secondary)",
          }}
        >
          <div className="flex items-start gap-1.5">
            <Info
              className="w-3.5 h-3.5 mt-0.5 shrink-0"
              style={{ color: "var(--kite-w-music)" }}
            />
            <div>
              <div className="font-medium" style={{ color: "var(--kite-text-primary)" }}>
                {isEn
                  ? "NetEase Cloud Music isn't reporting SMTC"
                  : "暂无法直接托管网易云音乐"}
              </div>
              <div className="mt-0.5 opacity-90">
                {isEn
                  ? "Its Windows client does not expose track, cover, or progress to Windows SMTC by default. You can optionally install BetterNCM + InfLink-rs and retry (note: it writes msimg32.dll into the client folder, may trigger AV warnings, and deleting that file restores defaults)."
                  : "由于网易云音乐 Windows 客户端默认未向系统上报 SMTC 媒体信息，Kite 无法读取其歌名、专辑封面与进度。如需完整托管，可自行尝试安装社区开源组件 BetterNCM + InfLink-rs 后重试（会向网易云目录写入 msimg32.dll，可能触发杀软误报或随升级失效，删除该文件即可还原）。"}
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              onClick={() => openMusicGuideUrl(BETTERNCM_URL)}
              className="inline-flex items-center gap-1 px-2 py-0.5 rounded-[6px] text-[10.5px] hover:bg-[var(--kite-surface-hover)] cursor-pointer"
              style={{
                border: "var(--kite-border-width) solid var(--kite-border-soft)",
                color: "var(--kite-text-primary)",
              }}
            >
              <span>BetterNCM</span>
              <ExternalLink className="w-2.5 h-2.5 opacity-75" />
            </button>
            <button
              type="button"
              onClick={() => openMusicGuideUrl(INFLINK_URL)}
              className="inline-flex items-center gap-1 px-2 py-0.5 rounded-[6px] text-[10.5px] hover:bg-[var(--kite-surface-hover)] cursor-pointer"
              style={{
                border: "var(--kite-border-width) solid var(--kite-border-soft)",
                color: "var(--kite-text-primary)",
              }}
            >
              <span>InfLink-rs</span>
              <ExternalLink className="w-2.5 h-2.5 opacity-75" />
            </button>
            <div className="flex-1" />
            <button
              type="button"
              onClick={() => {
                const app = neteaseNoticeApp;
                setNeteaseNoticeApp(null);
                setLaunching(true);
                if (launchTimerRef.current !== null) {
                  window.clearTimeout(launchTimerRef.current);
                }
                launchTimerRef.current = window.setTimeout(() => {
                  setLaunching(false);
                  launchTimerRef.current = null;
                }, 6000);
                selectMusicApp(app);
              }}
              className="px-2 py-0.5 rounded-[6px] text-[10.5px] hover:bg-[var(--kite-surface-hover)] cursor-pointer"
              style={{ color: "var(--kite-text-muted)" }}
            >
              {isEn ? "Launch anyway" : "仍然启动"}
            </button>
            <button
              type="button"
              onClick={() => setNeteaseNoticeApp(null)}
              className="px-2.5 py-0.5 rounded-[6px] text-[10.5px] font-medium text-white cursor-pointer"
              style={{ background: "var(--kite-w-music)" }}
            >
              {isEn ? "Got it" : "知道了"}
            </button>
          </div>
        </div>
      )}

      {/* 封面与曲目信息（点击打开对应播放器） */}
      {compact ? (
        <div className="flex items-center gap-3">
          <button
            type="button"
            onClick={handleOpenSource}
            title={
              music.sourceLabel
                ? isEn
                  ? `Open ${music.sourceLabel}`
                  : `打开 ${music.sourceLabel}`
                : isEn
                  ? "Select player"
                  : "选择播放器"
            }
            className="shrink-0 rounded-[12px] cursor-pointer transition-transform active:scale-95"
          >
            {music.coverUrl ? (
              <img
                src={music.coverUrl}
                alt=""
                draggable={false}
                className="w-12 h-12 rounded-[12px] object-cover shadow-md"
              />
            ) : (
              <div
                className="w-12 h-12 rounded-[12px] flex items-center justify-center text-white"
                style={{ background: "var(--kite-w-music-grad)" }}
              >
                <Music2 className="w-6 h-6" />
              </div>
            )}
          </button>
          <div className="min-w-0 flex-1">
            <button
              type="button"
              onClick={handleOpenSource}
              title={
                music.sourceLabel
                  ? isEn
                    ? `Open ${music.sourceLabel}`
                    : `打开 ${music.sourceLabel}`
                  : isEn
                    ? "Select player"
                    : "选择播放器"
              }
              className="block max-w-full text-left text-[14px] font-semibold truncate cursor-pointer hover:underline"
              style={{ color: "var(--kite-text-primary)" }}
            >
              {hasDisplayTrack
                ? music.title || (isEn ? "Unknown Track" : "未知曲目")
                : music.sourceLabel
                  ? music.sourceLabel
                  : isEn
                    ? "Nothing Playing"
                    : "当前暂无媒体播放"}
            </button>
            <div className="text-[11px] truncate" style={{ color: "var(--kite-text-secondary)" }}>
              {isNoSmtc
                ? isEn
                  ? "Launched, but no SMTC media info reported"
                  : "已启动，但该软件暂未上报系统媒体信息"
                : hasDisplayTrack
                  ? [music.artist, music.album].filter(Boolean).join(" · ") ||
                    (music.hasSession
                      ? "Windows SMTC"
                      : music.sourceLabel
                        ? isEn
                          ? `Click play to launch ${music.sourceLabel}`
                          : `点击播放将启动 ${music.sourceLabel}`
                        : isEn
                          ? "Last played"
                          : "上次播放记录")
                  : music.sourceLabel
                    ? isEn
                      ? `Click play to launch ${music.sourceLabel}`
                      : `点击播放将启动 ${music.sourceLabel}`
                    : isEn
                      ? "Pick a source above and click Play"
                      : "点击右上角切换音源，再点播放启动软件"}
            </div>
          </div>
        </div>
      ) : (
        <div className="flex flex-col items-center text-center">
          <button
            type="button"
            onClick={handleOpenSource}
            title={
              music.sourceLabel
                ? isEn
                  ? `Open ${music.sourceLabel}`
                  : `打开 ${music.sourceLabel}`
                : isEn
                  ? "Select player"
                  : "选择播放器"
            }
            className="rounded-[16px] cursor-pointer transition-transform active:scale-95"
          >
            {music.coverUrl ? (
              <img
                src={music.coverUrl}
                alt=""
                draggable={false}
                className="w-20 h-20 rounded-[16px] object-cover shadow-lg"
              />
            ) : (
              <div
                className="w-20 h-20 rounded-[16px] flex items-center justify-center text-white shadow-lg"
                style={{ background: "var(--kite-w-music-grad)" }}
              >
                <Disc3 className={["w-9 h-9", music.isPlaying ? "animate-spin" : ""].join(" ")} />
              </div>
            )}
          </button>
          <button
            type="button"
            onClick={handleOpenSource}
            title={
              music.sourceLabel
                ? isEn
                  ? `Open ${music.sourceLabel}`
                  : `打开 ${music.sourceLabel}`
                : isEn
                  ? "Select player"
                  : "选择播放器"
            }
            className="mt-2.5 text-[15px] font-semibold truncate max-w-full cursor-pointer hover:underline"
            style={{ color: "var(--kite-text-primary)" }}
          >
            {hasDisplayTrack
              ? music.title || (isEn ? "Unknown Track" : "未知曲目")
              : music.sourceLabel
                ? music.sourceLabel
                : isEn
                  ? "Nothing Playing"
                  : "暂无播放曲目"}
          </button>
          <div className="text-[12px] truncate max-w-full" style={{ color: "var(--kite-text-secondary)" }}>
            {isNoSmtc
              ? isEn
                ? "Launched, no SMTC session reported"
                : "已启动，暂未上报系统媒体信息"
              : hasDisplayTrack
                ? music.artist ||
                  (music.hasSession
                    ? "Windows SMTC"
                    : music.sourceLabel
                      ? isEn
                        ? `Play to launch ${music.sourceLabel}`
                        : `点击播放启动 ${music.sourceLabel}`
                      : isEn
                        ? "Last played"
                        : "上次播放记录")
                : music.sourceLabel
                  ? isEn
                    ? `Play to launch ${music.sourceLabel}`
                    : `点击播放启动 ${music.sourceLabel}`
                  : isEn
                    ? "Select an app source to launch"
                    : "选择播放源后点击播放启动"}
          </div>
          {music.album && (
            <div className="mt-0.5 text-[11px] truncate max-w-full" style={{ color: "var(--kite-text-muted)" }}>
              {music.album}
            </div>
          )}
        </div>
      )}

      {/* 可拖拽进度条（离线保留上次进度，但禁用拖拽） */}
      <div className="mt-3">
        <div className="relative h-4 flex items-center">
          <div
            className="h-[4px] w-full rounded-full overflow-hidden"
            style={{ background: "var(--kite-tick-track-bg)" }}
          >
            <div
              className="h-full rounded-full"
              style={{
                width: `${pct}%`,
                background: "var(--kite-w-music)",
                opacity: music.hasSession ? 1 : 0.65,
              }}
            />
          </div>
          {music.hasSession && music.durationSec > 0 && (
            <input
              type="range"
              min={0}
              max={maxDur}
              value={Math.min(maxDur, displayPos)}
              onChange={(e) => setSeekingSec(Number(e.target.value))}
              onMouseUp={() => {
                if (seekingSec !== null) {
                  seekMusic(seekingSec);
                  setSeekingSec(null);
                }
              }}
              onTouchEnd={() => {
                if (seekingSec !== null) {
                  seekMusic(seekingSec);
                  setSeekingSec(null);
                }
              }}
              className="absolute inset-0 w-full opacity-0 cursor-pointer"
              aria-label={isEn ? "Seek position" : "调节播放进度"}
            />
          )}
        </div>
        <div
          className="flex justify-between kite-tabular text-[10px]"
          style={{ color: "var(--kite-text-muted)" }}
        >
          <span>{formatMmSs(displayPos)}</span>
          <span>{music.durationSec > 0 ? formatMmSs(music.durationSec) : "--:--"}</span>
        </div>
      </div>

      {/* 播控与静音/音量 */}
      <div className="mt-2 flex items-center justify-between gap-2">
        {!compact && (
          <button
            type="button"
            disabled={!music.hasSession}
            onClick={toggleMusicShuffle}
            title={isEn ? "Shuffle" : "随机播放"}
            className="p-1.5 rounded-full hover:bg-[var(--kite-surface-hover)] disabled:opacity-40"
            style={{ color: music.shuffle ? "var(--kite-w-music)" : "var(--kite-text-muted)" }}
          >
            <Shuffle className="w-3.5 h-3.5" />
          </button>
        )}

        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={!music.hasSession}
            onClick={() => sendMusicCommand("prev")}
            title={isEn ? "Previous" : "上一曲"}
            className="kite-control-btn w-7 h-7 rounded-full flex items-center justify-center disabled:opacity-45"
          >
            <SkipBack className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={handlePlayClick}
            title={
              music.hasSession
                ? music.isPlaying
                  ? isEn
                    ? "Pause"
                    : "暂停"
                  : isEn
                    ? "Play"
                    : "播放"
                : music.sourceLabel
                  ? isEn
                    ? `Launch ${music.sourceLabel} & Play`
                    : `启动${music.sourceLabel}并播放`
                  : isEn
                    ? "Select Source & Play"
                    : "选择播放源并启动"
            }
            className="w-8 h-8 rounded-full flex items-center justify-center text-white transition-transform active:scale-95"
            style={{ background: "var(--kite-w-music)" }}
          >
            {music.isPlaying ? (
              <Pause className="w-3.5 h-3.5" />
            ) : (
              <Play className="w-3.5 h-3.5 translate-x-[0.5px]" />
            )}
          </button>
          <button
            type="button"
            disabled={!music.hasSession}
            onClick={() => sendMusicCommand("next")}
            title={isEn ? "Next" : "下一曲"}
            className="kite-control-btn w-7 h-7 rounded-full flex items-center justify-center disabled:opacity-45"
          >
            <SkipForward className="w-3.5 h-3.5" />
          </button>
        </div>

        {!compact ? (
          <button
            type="button"
            disabled={!music.hasSession}
            onClick={cycleMusicRepeat}
            title={
              music.repeatMode === "track"
                ? isEn
                  ? "Repeat One"
                  : "单曲循环"
                : music.repeatMode === "list"
                  ? isEn
                    ? "Repeat All"
                    : "列表循环"
                  : isEn
                    ? "Repeat Off"
                    : "关闭循环"
            }
            className="p-1.5 rounded-full hover:bg-[var(--kite-surface-hover)] disabled:opacity-40"
            style={{
              color:
                music.repeatMode !== "none" ? "var(--kite-w-music)" : "var(--kite-text-muted)",
            }}
          >
            <RepeatIcon className="w-3.5 h-3.5" />
          </button>
        ) : (
          <div
            ref={volumeRowRef}
            title={isEn ? "Volume (scroll to adjust)" : "音量（支持滚轮调节）"}
            className="flex items-center gap-1.5 w-24"
          >
            <button
              type="button"
              onClick={toggleMusicMute}
              title={music.muted ? (isEn ? "Unmute" : "取消静音") : isEn ? "Mute" : "静音"}
              className="p-0.5 rounded hover:bg-[var(--kite-surface-hover)] shrink-0"
              style={{ color: music.muted ? "var(--kite-danger)" : "var(--kite-text-muted)" }}
            >
              <VolumeIcon className="w-3.5 h-3.5" />
            </button>
            <input
              type="range"
              min={0}
              max={100}
              value={music.muted ? 0 : music.volume}
              onChange={(e) => setMusicVolume(Number(e.target.value))}
              aria-label={isEn ? "Music volume (scroll to adjust)" : "音乐音量（支持滚轮调节）"}
              className="w-full accent-[var(--kite-w-music)] h-1"
            />
          </div>
        )}
      </div>

      {!compact && (
        <div
          ref={volumeRowRef}
          title={isEn ? "Volume (scroll to adjust)" : "音量（支持滚轮调节）"}
          className="mt-2.5 flex items-center gap-2"
        >
          <button
            type="button"
            onClick={toggleMusicMute}
            title={music.muted ? (isEn ? "Unmute" : "取消静音") : isEn ? "Mute" : "静音"}
            className="p-0.5 rounded hover:bg-[var(--kite-surface-hover)] shrink-0"
            style={{ color: music.muted ? "var(--kite-danger)" : "var(--kite-text-muted)" }}
          >
            <VolumeIcon className="w-3.5 h-3.5" />
          </button>
          <input
            type="range"
            min={0}
            max={100}
            value={music.muted ? 0 : music.volume}
            onChange={(e) => setMusicVolume(Number(e.target.value))}
            aria-label={isEn ? "Music volume (scroll to adjust)" : "音乐音量（支持滚轮调节）"}
            className="w-full accent-[var(--kite-w-music)] h-1"
          />
          <span
            className="kite-tabular text-[10px] w-7 text-right shrink-0"
            style={{ color: "var(--kite-text-muted)" }}
          >
            {music.muted ? 0 : music.volume}%
          </span>
        </div>
      )}
    </div>
  );
};
