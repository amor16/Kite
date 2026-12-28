"""
Kite 简体中文软件介绍视频自动录制与合成脚本 (约 40-45 秒 · 1080p)

依赖:
  pip install playwright edge-tts
  playwright install chromium
  并确保系统 PATH 中已安装 ffmpeg

运行:
  python scripts/promo-video/record_and_build.py
"""

from __future__ import annotations

import asyncio
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path
from typing import Dict, List

import edge_tts
from playwright.async_api import Page, async_playwright

ROOT = Path(__file__).resolve().parents[2]
UI_DIR = ROOT / "ui-topbar"
OUT_DIR = Path(__file__).resolve().parent / "out"
WORK_DIR = Path(__file__).resolve().parent / "tmp"

VOICE = "zh-CN-YunxiNeural"  # 沉稳科技感男声，可改为 zh-CN-XiaoxiaoNeural
PORT = 4173
LOCAL_HOST = "127.0.0.1"
PREVIEW_URL = f"{'http'}://{LOCAL_HOST}:{PORT}/"

SCENES: List[Dict[str, str]] = [
    {
        "id": "01_intro",
        "title": "替代开始菜单 · 托管 Windows 一切启动",
        "narration": "告别繁杂的传统开始菜单，重新定义 Windows 启动体验。这就是 Kite，一款为效率而生的桌面启动器。",
    },
    {
        "id": "02_apps",
        "title": "分组固定分区 · 全部应用一键直达",
        "narration": "它集自适应搜索与分组应用矩阵于一体，无论是固定分区还是全部应用，都能一秒直达，托管你日常的一切启动。",
    },
    {
        "id": "03_widgets",
        "title": "灵动岛微卡 · 侧边停靠组件",
        "narration": "顶部灵动岛支持番茄钟、下班倒计时、日历与分组待办，超出上限自动收纳至溢出菜单，点击即用。",
    },
    {
        "id": "04_library",
        "title": "11 个模块化组件 · 一键预设切换",
        "narration": "内置十一个模块化组件，支持均衡、日常与开发者三种预设，按启用状态快速筛选，自由组合你的工作台。",
    },
    {
        "id": "05_light",
        "title": "白色浅色主题 · 通透轻盈",
        "narration": "除了沉稳的深色模式，Kite 还提供通透轻盈的白色浅色主题，白天办公更加清晰舒适。",
    },
    {
        "id": "06_bauhaus",
        "title": "包豪斯主题 · 几何秩序美学",
        "narration": "更有独具一格的包豪斯主题，暖纸面底色、硬朗边框与几何序号，让效率工具也充满设计感。",
    },
    {
        "id": "07_outro",
        "title": "Kite · 托管 Windows 的一切启动",
        "narration": "从应用启动到专注日程，一屏掌控。Kite，托管 Windows 的一切启动。",
    },
]


def ensure_dirs() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    WORK_DIR.mkdir(parents=True, exist_ok=True)


def check_ffmpeg() -> str:
    exe = shutil.which("ffmpeg")
    if not exe:
        raise RuntimeError("未检测到 ffmpeg，请先安装并加入系统 PATH（如 winget install Gyan.FFmpeg）。")
    return exe


def probe_duration(ffmpeg_exe: str, media_path: Path) -> float:
    ffprobe = shutil.which("ffprobe")
    if ffprobe:
        out = subprocess.check_output(
            [
                ffprobe,
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
                str(media_path),
            ],
            text=True,
        ).strip()
        return float(out)
    proc = subprocess.run(
        [ffmpeg_exe, "-i", str(media_path)],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    for line in proc.stderr.splitlines():
        if "Duration:" in line:
            part = line.split("Duration:")[1].split(",")[0].strip()
            h, m, s = part.split(":")
            return int(h) * 3600 + int(m) * 60 + float(s)
    return 5.0


async def synthesize_all_tts() -> List[Path]:
    paths: List[Path] = []
    for scene in SCENES:
        audio_path = WORK_DIR / f"{scene['id']}.mp3"
        print(f"[TTS] 生成旁白: {scene['id']} ...")
        comm = edge_tts.Communicate(scene["narration"], VOICE, rate="+4%")
        await comm.save(str(audio_path))
        paths.append(audio_path)
    return paths


def fmt_srt_time(seconds: float) -> str:
    ms = int(round(seconds * 1000))
    h = ms // 3600000
    ms %= 3600000
    m = ms // 60000
    ms %= 60000
    s = ms // 1000
    ms %= 1000
    return f"{h:02d}:{m:02d}:{s:02d},{ms:03d}"


def build_srt(durations: List[float], gap_sec: float = 0.45) -> Path:
    srt_path = OUT_DIR / "kite_intro_zh.srt"
    cursor = 0.0
    lines: List[str] = []
    for idx, (scene, dur) in enumerate(zip(SCENES, durations), start=1):
        start = cursor
        end = cursor + dur
        lines.append(str(idx))
        lines.append(f"{fmt_srt_time(start)} --> {fmt_srt_time(end)}")
        lines.append(scene["narration"])
        lines.append("")
        cursor = end + gap_sec
    srt_path.write_text("\n".join(lines), encoding="utf-8")
    return srt_path


async def set_theme(page: Page, theme: str) -> None:
    await page.evaluate(
        """(t) => {
            document.documentElement.dataset.theme = t;
            try {
                localStorage.setItem('kite.prefs.v1', JSON.stringify({ theme: t, locale: 'zh-CN' }));
            } catch {}
        }""",
        theme,
    )


async def show_caption_overlay(page: Page, title: str, subtitle: str) -> None:
    await page.evaluate(
        """({ title, subtitle }) => {
            let el = document.getElementById('kite-promo-overlay');
            if (!el) {
                el = document.createElement('div');
                el.id = 'kite-promo-overlay';
                Object.assign(el.style, {
                    position: 'fixed',
                    left: '50%',
                    bottom: '28px',
                    transform: 'translateX(-50%)',
                    zIndex: '99999',
                    padding: '10px 22px',
                    borderRadius: '999px',
                    background: 'rgba(15, 18, 26, 0.78)',
                    backdropFilter: 'blur(14px)',
                    border: '1px solid rgba(255,255,255,0.16)',
                    color: '#ffffff',
                    fontFamily: '"Microsoft YaHei UI", "Segoe UI", sans-serif',
                    textAlign: 'center',
                    boxShadow: '0 12px 36px rgba(0,0,0,0.35)',
                    pointerEvents: 'none',
                    transition: 'opacity 280ms ease',
                    maxWidth: '82vw',
                });
                const tEl = document.createElement('div');
                tEl.id = 'kite-promo-title';
                Object.assign(tEl.style, { fontSize: '13px', fontWeight: '600', letterSpacing: '0.5px', opacity: '0.88' });
                const sEl = document.createElement('div');
                sEl.id = 'kite-promo-sub';
                Object.assign(sEl.style, { fontSize: '16px', marginTop: '3px', fontWeight: '500' });
                el.appendChild(tEl);
                el.appendChild(sEl);
                document.body.appendChild(el);
            }
            document.getElementById('kite-promo-title').textContent = title;
            document.getElementById('kite-promo-sub').textContent = subtitle;
        }""",
        {"title": title, "subtitle": subtitle},
    )


async def wait_scene(start_mono: float, target_sec: float) -> None:
    remain = target_sec - (time.monotonic() - start_mono)
    if remain > 0:
        await asyncio.sleep(remain)


async def record_ui(durations: List[float], gap_sec: float = 0.45) -> Path:
    video_tmp = WORK_DIR / "video_raw"
    if video_tmp.exists():
        shutil.rmtree(video_tmp)
    video_tmp.mkdir(parents=True, exist_ok=True)

    print("[Build] 确保 ui-topbar 为最新构建 ...")
    subprocess.run(["npm", "run", "build"], cwd=str(UI_DIR), shell=(os.name == "nt"), check=True)

    server = subprocess.Popen(
        ["npx", "vite", "preview", "--host", LOCAL_HOST, "--port", str(PORT), "--strictPort"],
        cwd=str(UI_DIR),
        shell=(os.name == "nt"),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    time.sleep(2.2)

    try:
        async with async_playwright() as p:
            browser = await p.chromium.launch(headless=True)
            context = await browser.new_context(
                viewport={"width": 1920, "height": 1080},
                record_video_dir=str(video_tmp),
                record_video_size={"width": 1920, "height": 1080},
                locale="zh-CN",
            )
            page = await context.new_page()
            await page.add_init_script(
                """() => {
                    localStorage.setItem('kite.prefs.v1', JSON.stringify({ theme: 'dark', locale: 'zh-CN' }));
                    localStorage.setItem('kite.widgets.layout.v1', JSON.stringify({ activePreset: 'balanced' }));
                }"""
            )
            await page.goto(PREVIEW_URL, wait_until="networkidle")
            await page.wait_for_timeout(800)

            # 场景 1: 深色主题开场
            t0 = time.monotonic()
            await set_theme(page, "dark")
            await show_caption_overlay(page, SCENES[0]["title"], SCENES[0]["narration"])
            await wait_scene(t0, durations[0] + gap_sec)

            # 场景 2: 全部应用 / 固定分区切换
            t0 = time.monotonic()
            await show_caption_overlay(page, SCENES[1]["title"], SCENES[1]["narration"])
            all_tab = page.get_by_role("button", name="全部应用")
            if await all_tab.count() > 0:
                await all_tab.first.click()
                await page.wait_for_timeout(2000)
            pinned_tab = page.get_by_role("button", name="固定分区")
            if await pinned_tab.count() > 0:
                await pinned_tab.first.click()
            await wait_scene(t0, durations[1] + gap_sec)

            # 场景 3: 灵动岛与侧边停靠组件展示
            t0 = time.monotonic()
            await show_caption_overlay(page, SCENES[2]["title"], SCENES[2]["narration"])
            expand_month = page.get_by_role("button", name="展开月历")
            if await expand_month.count() > 0:
                await expand_month.first.click()
                await page.wait_for_timeout(1800)
                collapse_month = page.get_by_role("button", name="收起月历")
                if await collapse_month.count() > 0:
                    await collapse_month.first.click()
            await wait_scene(t0, durations[2] + gap_sec)

            # 场景 4: 组件库弹窗与筛选
            t0 = time.monotonic()
            await show_caption_overlay(page, SCENES[3]["title"], SCENES[3]["narration"])
            await page.evaluate("() => window.chrome?.webview?.postMessage?.({ type: 'toggle_widget_launcher' })")
            await page.wait_for_timeout(400)
            add_btn = page.locator("button.kite-widget-icon-btn--add")
            if await add_btn.count() > 0:
                await add_btn.first.click()
                await page.wait_for_timeout(1200)
                on_filter = page.get_by_role("button", name="已启用")
                if await on_filter.count() > 0:
                    await on_filter.first.click()
                    await page.wait_for_timeout(1000)
                done_btn = page.get_by_role("button", name="完成")
                if await done_btn.count() > 0:
                    await done_btn.first.click()
            await wait_scene(t0, durations[3] + gap_sec)

            # 场景 5: 白色浅色主题
            t0 = time.monotonic()
            await set_theme(page, "light")
            await show_caption_overlay(page, SCENES[4]["title"], SCENES[4]["narration"])
            await wait_scene(t0, durations[4] + gap_sec)

            # 场景 6: 包豪斯主题
            t0 = time.monotonic()
            await set_theme(page, "bauhaus")
            await show_caption_overlay(page, SCENES[5]["title"], SCENES[5]["narration"])
            await wait_scene(t0, durations[5] + gap_sec)

            # 场景 7: 收尾
            t0 = time.monotonic()
            await set_theme(page, "dark")
            await show_caption_overlay(page, SCENES[6]["title"], SCENES[6]["narration"])
            await wait_scene(t0, durations[6] + 0.8)

            await context.close()
            await browser.close()

        recorded = sorted(video_tmp.glob("*.webm"), key=lambda x: x.stat().st_mtime, reverse=True)
        if not recorded:
            raise RuntimeError("Playwright 未生成视频文件。")
        return recorded[0]
    finally:
        server.terminate()


def concat_audio_with_gaps(ffmpeg_exe: str, audio_paths: List[Path], gap_sec: float = 0.45) -> Path:
    silence = WORK_DIR / "silence.mp3"
    subprocess.run(
        [
            ffmpeg_exe,
            "-y",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=24000:cl=mono",
            "-t",
            str(gap_sec),
            "-q:a",
            "9",
            "-acodec",
            "libmp3lame",
            str(silence),
        ],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    list_file = WORK_DIR / "audio_list.txt"
    entries: List[str] = []
    for i, ap in enumerate(audio_paths):
        entries.append(f"file '{ap.as_posix()}'")
        if i < len(audio_paths) - 1:
            entries.append(f"file '{silence.as_posix()}'")
    list_file.write_text("\n".join(entries), encoding="utf-8")

    merged = WORK_DIR / "narration_full.mp3"
    subprocess.run(
        [
            ffmpeg_exe,
            "-y",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
            str(list_file),
            "-c:a",
            "libmp3lame",
            "-b:a",
            "192k",
            str(merged),
        ],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    return merged


def mux_final_video(ffmpeg_exe: str, raw_video: Path, narration: Path) -> Path:
    out_mp4 = OUT_DIR / "kite_intro_zh.mp4"
    print(f"[FFmpeg] 合成最终视频 -> {out_mp4}")
    subprocess.run(
        [
            ffmpeg_exe,
            "-y",
            "-i",
            str(raw_video),
            "-i",
            str(narration),
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "20",
            "-pix_fmt",
            "yuv420p",
            "-r",
            "30",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-shortest",
            str(out_mp4),
        ],
        check=True,
    )
    return out_mp4


async def main() -> None:
    ensure_dirs()
    ffmpeg_exe = check_ffmpeg()

    audio_paths = await synthesize_all_tts()
    durations = [probe_duration(ffmpeg_exe, p) for p in audio_paths]
    total_sec = sum(durations) + 0.45 * (len(durations) - 1)
    print(f"[Info] 总旁白时长约 {total_sec:.1f} 秒")

    srt_path = build_srt(durations)
    print(f"[Info] 已生成字幕: {srt_path}")

    narration_full = concat_audio_with_gaps(ffmpeg_exe, audio_paths)
    raw_video = await record_ui(durations)
    final_mp4 = mux_final_video(ffmpeg_exe, raw_video, narration_full)

    meta = {
        "video": str(final_mp4),
        "srt": str(srt_path),
        "duration_sec": round(total_sec, 2),
        "scenes": [
            {"id": s["id"], "title": s["title"], "duration_sec": round(d, 2)}
            for s, d in zip(SCENES, durations)
        ],
    }
    (OUT_DIR / "manifest.json").write_text(
        json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    print(f"[Done] 视频生成完成: {final_mp4}")


if __name__ == "__main__":
    try:
        asyncio.run(main())
    except KeyboardInterrupt:
        sys.exit(130)
