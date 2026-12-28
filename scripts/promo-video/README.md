# Kite 简体中文介绍视频自动生成脚本

基于你本机当前的 `ui-topbar` 真实前端界面，自动完成：
1. 生成 **简体中文科技感旁白**（`edge-tts`）与对应 `.srt` 字幕
2. 使用 **Playwright** 驱动最新构建的真实 Kite UI，按旁白时长精准推进 **7 个分镜（约 40–45 秒）**：
   - 01 开场：替代传统开始菜单，深色模式完整登场
   - 02 分组固定分区 / 全部应用切换
   - 03 灵动岛微卡与侧边停靠组件（日历周/月视图等）
   - 04 组件库弹窗与 11 个模块化组件筛选
   - 05 **白色浅色主题**（`data-theme="light"`）实机切换
   - 06 **包豪斯主题**（`data-theme="bauhaus"`）实机切换（暖纸面 + `01 //` 序号）
   - 07 收尾品牌镜头
3. 使用 **ffmpeg** 合成为 `1920x1080`、30fps 的 `out/kite_intro_zh.mp4`

## 一次性准备依赖

```powershell
pip install playwright edge-tts
playwright install chromium
winget install Gyan.FFmpeg
```

## 一键生成视频

在 `D:\02_Code\Kite` 根目录运行：

```powershell
python scripts/promo-video/record_and_build.py
```

输出文件位于 `scripts/promo-video/out/`：
- `kite_intro_zh.mp4`（1080p 带简体中文旁白与底部标题字幕条）
- `kite_intro_zh.srt`（外挂字幕文件）
- `manifest.json`（各分镜时长记录）

## 常用自定义

- 修改 `record_and_build.py` 中的 `VOICE` 可切换配音（如 `zh-CN-XiaoxiaoNeural` 女声、`zh-CN-YunxiNeural` 男声）。
- 修改 `SCENES` 中的 `narration` 文案即可自动重新匹配每个分镜的停留节奏。
