<div align="center">

# Kite

**轻量、无侵入的 Windows 桌面启动面板与灵动岛组件工作台。**

[English](./README.md) · **简体中文**

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D4?style=flat-square)](https://github.com/amor16/Kite)
[![Stack](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Win32%20%2B%20WebView2-dea584?style=flat-square)](https://github.com/amor16/Kite)
[![Release](https://img.shields.io/badge/Release-v0.1.0-10b981?style=flat-square)](https://github.com/amor16/Kite/releases)

</div>

---

**Kite** 是一个替代 Windows `Win+S`（并可选替代系统开始菜单）的轻量桌面启动与微件工作台——全程不注入 `explorer.exe`、不篡改系统壳。按下 `Win+S` 即刻弹出，退出 Kite 后系统快捷键与开始菜单立即 100% 恢复原状。

> 为什么叫 **Kite（风筝）**？风筝是一根细线牵着、贴着桌面轻盈起飞的东西——正如 Kite 以独立单文件常驻进程安静运行，一按即出，牵起你的常用应用、系统控制与效率组件。

<p align="center">
  <img src="./docs/assets/screenshots/app-dark-zh.png" alt="Kite v0.1.0 — 深色主题主界面" width="100%" />
</p>

---

## 界面预览

<table>
  <tr>
    <td align="center" width="50%">
      <img src="./docs/assets/screenshots/app-light-zh.png" alt="浅色冷云主题" width="100%" />
      <br /><sub><b>浅色冷云主题</b> — 通透清新的浅色工作台</sub>
    </td>
    <td align="center" width="50%">
      <img src="./docs/assets/screenshots/app-bauhaus-zh.png" alt="包豪斯暖纸白主题" width="100%" />
      <br /><sub><b>包豪斯主题</b> — 暖纸白底色、1.5px 利落黑框与等宽序号</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="./docs/assets/screenshots/app-library-zh.png" alt="组件库弹窗" width="100%" />
      <br /><sub><b>组件库</b> — 按需启停，自由拖拽至顶栏灵动岛或左右侧大窗口</sub>
    </td>
    <td align="center" width="50%">
      <img src="./docs/assets/screenshots/app-calendar-zh.png" alt="日历与待办一体化微卡" width="100%" />
      <br /><sub><b>日历与待办</b> — 周/月历、农历节日、重复日程与待办清单合一</sub>
    </td>
  </tr>
</table>

---

## 核心特性

### 极速启动与窗口管理
- **完整接管 `Win+S`**：采用低级键盘钩子加延迟转发 Win 键机制，弹出 Kite 时不惊动系统原生搜索或开始菜单，同时完整保留 `Win+E`、`Win+D`、`Win+Tab` 等所有系统组合键。
- **可选替换系统开始菜单**：在设置中可随时开关「替换系统开始菜单」（接管单击 `Win` 键与点击任务栏开始按钮），关闭开关或退出 Kite 立即还原。
- **固定分区与全部应用**：自动扫描开始菜单应用，支持瀑布流分组拖拽编排、多选批量启动、带安全确认的管理员启动模式，以及顶栏即时搜索本地应用或网页。
- **最小化托盘快速唤回**：底栏集中展示已运行/最小化托盘应用，一键切回窗口。

### 顶栏灵动岛与模块化组件库
在**组件库**中按需启用组件，并自由拖拽至**顶栏灵动岛**（最多 6 颗胶囊）或主面板**左 / 右侧停靠大窗口**：

| 组件 | 说明 |
| :--- | :--- |
| **日历与待办** | 一体化周/月历，支持农历等多历法、按公历/农历重复日程与待办清单管理。 |
| **快捷控制中心** | 真实系统调用：屏幕亮度、主音量与静音、Wi-Fi 开关/扫描连网、蓝牙开关与设备列表、防休眠、电池状态与勿扰模式。 |
| **音乐播放器** | 基于 Windows SMTC 的多音源媒体播控（播放/暂停、切歌、进度拖动、专辑封面、音量、随机/循环与音源切换）。 |
| **系统监控** | 纯 Win32 实时采样 CPU 占用、核心与基准频率、内存占用与实时上下行网速（支持自动探测并快捷打开 Argus）。 |
| **剪贴板历史** | 系统剪贴板文本实时监听、HEX 色值块预览、置顶收藏、关键字筛选与一键复制。 |
| **倒计时与纪念日** | 支持精确到分钟的下班倒计时，以及绑定真实目标日期、按天自动计算「还有 X 天 / 就是今天 / 已过 X 天」的纪念日与倒数日。 |
| **速记便签** | 随手记录草稿与代码片段，实时统计行数与字数，支持一键复制与清空。 |

### 通知、主题与多语言
- **无焦点底部迷你通知胶囊**：基于 Windows `UserNotificationListener` 与托盘闪烁聚合的无焦点 Direct2D 悬浮胶囊，不抢占键盘焦点，严格联动勿扰开关。
- **三套内置主题**：**深色（Dark）**、**浅色（Light）**、**包豪斯（Bauhaus）**，并支持**跟随系统**自动切换深浅色。
- **语言默认跟随系统**：首次启动自动匹配 Windows 系统显示语言（中文系统自动显示简体中文，英文及其他语言系统默认显示 English），随时可在界面手动切换。

---

## 安装与构建

### 方式一：下载预编译单文件（推荐）
1. 前往 [GitHub Releases](https://github.com/amor16/Kite/releases) 下载最新版 `kite.exe`。
2. 双击直接运行，零外部安装依赖（复用系统自带 Microsoft Edge WebView2 运行时）。

### 方式二：从源码构建并安装

**环境要求**：
- Windows 10 / 11 (x64)，内置 Microsoft Edge WebView2 Runtime
- [Rust 工具链](https://rustup.rs/)（stable）
- [Node.js](https://nodejs.org/) 20+

**一键构建并安装到本机**（自动构建 `ui-topbar`、打包单文件 `kite.exe`、安装到 `%LOCALAPPDATA%\Kite`、创建开始菜单快捷方式、配置标准开机自启并启动）：

```powershell
git clone https://github.com/amor16/Kite.git
cd Kite
.\scripts\install.ps1
```

**仅本地手动编译**：

```powershell
cd ui-topbar
npm install
npm run build
cd ..
cargo build --release
```

编译完成后，前端静态资源会内嵌进单文件产物 `target\release\kite.exe`。

**卸载**：

```powershell
.\scripts\uninstall.ps1            # 卸载程序、快捷方式与自启项，保留 %APPDATA%\Kite 用户数据
.\scripts\uninstall.ps1 -PurgeData # 彻底清除程序及全部本地配置数据
```

---

## 常用快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `Win + S` | 呼出 / 收起 Kite 启动面板（默认触发方式） |
| `Win` *（可选）* | 在设置中开启「替换系统开始菜单」后，单击即可呼出 Kite |
| `Esc` | 关闭当前浮窗或收起 Kite 面板 |
| `Alt + F4` | 退出 Kite 并立即将所有热键归还系统 |

---

## 目录结构

```text
Kite/
├── Cargo.toml                 # Rust 宿主（windows crate 0.58 + webview2-com，LTO + strip）
├── build.rs                   # 编译期将 ui-topbar/dist 打包内嵌至单文件 exe
├── src/
│   ├── main.rs                # Win32 窗口宿主、消息循环与 WebView2 桥接
│   ├── hook.rs                # 可完全还原的 Win+S / 可选单击 Win 键盘与鼠标钩子
│   ├── apps.rs / pins.rs      # 开始菜单应用扫描与固定分组持久化
│   ├── controls.rs            # 亮度、音量、Wi-Fi、蓝牙、电池与防休眠控制
│   ├── smtc.rs                # Windows SMTC 多音源媒体控制
│   ├── sysmon.rs              # 纯 Win32 CPU、内存、网速采样与 Argus 检测
│   ├── clipboard.rs           # 系统剪贴板实时监听
│   ├── notify_toast.rs        # 底部无焦点 Direct2D 迷你通知胶囊
│   ├── settings.rs            # 本地配置与标准 HKCU Run 开机自启
│   └── topbar_webview.rs / pinned_webview.rs
├── ui-topbar/                 # React 19 + TypeScript + Tailwind CSS v4 前端
│   └── src/
│       ├── components/        # 顶栏、固定分区、全部应用、侧边停靠列与各微件
│       ├── stores/            # 偏好设置、组件布局与组件数据 Store
│       ├── styles/            # Dark / Light / Bauhaus 三套主题变量
│       └── lib/               # 多语言、多历法与动效配置
└── scripts/
    ├── install.ps1            # 一键编译并安装至 %LOCALAPPDATA%\Kite
    └── uninstall.ps1          # 完整卸载脚本
```

---

## 无侵入设计原则

Kite 坚持克制、可完全还原的工程底线：
- 纯独立用户态进程运行，不注入、不修补、不重启 `explorer.exe`、`StartMenuExperienceHost` 或 `SearchHost`；
- 不通过组策略或注册表禁用 Windows 原生开始菜单与搜索功能；
- 退出 Kite 后立即卸载全部钩子，系统行为与启动前完全一致。

---

## 更多文档

设计文档、技术选型与验证记录均沉淀在 [`docs/`](./docs/) 目录中。
- [English README](./README.md)
