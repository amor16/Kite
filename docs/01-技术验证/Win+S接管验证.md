# Win+S 接管验证

**结论：可以先接管 Win+S，且不惊动系统原生搜索与开始菜单。**

这份文档记录验证全过程，包括两条走不通的路和最终方案。核心技术点是**延迟转发 Win 键**。

---

## 一、先排掉的路

### 1. RegisterHotKey 抢注 —— 死路

第一反应是直接注册热键：

```rust
RegisterHotKey(None, 1, MOD_WIN | MOD_NOREPEAT, VK_S)
```

返回 `Err(0x80070581)`，即 `ERROR_HOTKEY_ALREADY_REGISTERED`「热键已注册」。

Win+S 已被系统独占注册，这条路**结构性不可行**，不必再试。

### 2. 低级键盘钩子只吞 S —— 半死路

退而用 `SetWindowsHookEx(WH_KEYBOARD_LL)`，在回调里判断「S 按下 + Win 处于按下状态」就返回 1 吞掉。

结果：**面板弹出来了，开始菜单也一起弹出来了。**

这是整个项目最关键的一次弯路。

---

## 二、根因：为什么吞掉 S 反而会弹出开始菜单

系统的判定逻辑是：

> Win 按下 → 期间**没有任何其他键被处理** → 松开即判定为单击 Win → 弹开始菜单

S 被钩子吞掉，对系统来说等于「这段时间什么都没发生」，于是只剩一次孤零零的 Win 单击。**吞掉组合键里的字母，等于什么都没做。**

与之对照：Win+E 能正常开资源管理器，正是因为 E 放行了，系统看见了一个真实组合。

**所以要拦的不是 S，是 Win。**

---

## 三、方案：延迟转发 Win 键

Win 按下时**先扣住不转发给系统**，等看清后面按的是什么，再决定怎么还回去。

| 场景 | 处理 |
|---|---|
| Win 松开，期间无其他键 | 补发 Win down + Win up → 开始菜单照常弹 |
| Win + S | 整个组合吃掉，一个字节都不给系统 → **什么都不弹** |
| Win + E / D / Tab… | 补发 Win down，当前键放行 → 组合键照常工作 |

状态机只有两个变量：`win_pending`（Win 被扣住还没还）和 `win_held`（物理 Win 是否按着）。

```
Win down   → win_pending = true，吞掉，不转发
S down     → 命中！win_pending = false，吞掉，弹面板
S up       → 吞掉
Win up     → win_pending 若仍为 true，补发 Win down + Win up
```

### 补发的自杀问题

用 `SendInput` 补发 Win，钩子会再次收到自己发出的键，形成死循环。

解法：给补发的键打标记。

```rust
const KITE_TAG: usize = 0x4B495445; // "KITE" ASCII

// 发送时
let mut inp = INPUT { r#type: INPUT_KEYBOARD, ..Default::default() };
inp.Anonymous.ki.wVk = VK_LWIN;
inp.Anonymous.ki.dwExtraInfo = KITE_TAG;
SendInput(&[inp], size_of::<INPUT>() as i32);

// 钩子里
if kb.dwExtraInfo == KITE_TAG { return CallNextHookEx(...); }
```

**注意：豁免条件必须是「等于自己的标记」，不能写成 `LLKHF_INJECTED`。**

踩过的坑：一度用 `if kb.flags.0 & LLKHF_INJECTED != 0 { 放行 }`，结果自动化测试用 `keybd_event` 注入的按键也被当成自己人放行，测了半天测不出拦截效果，误判为方案失败。**这个豁免只能认自己的签名。**

### 代价

单按 Win 开开始菜单时，系统要等你松开才判定。而 Windows 本来就是松开才弹，所以**实际无感**。

这套逻辑与 AutoHotkey 的 `#s::` 完全相同——AHK 早就在 Windows 上稳定用了十几年，说明这条路是被长期验证的，不是野路子。

---

## 四、验证过程与证据

### 关键日志序列

最终成功的日志：

```
vk=0x5b down=true  pending=false    ← Win 按下，扣住
vk=0x53 down=true  pending=true     ← S 按下，命中
[show] panel shown                  ← 面板弹出
vk=0x53 down=false                  ← S 松开
vk=0x5b down=false                  ← Win 松开，pending 已清零，不补发
```

系统全程没收到任何键，所以**没有任何系统 UI 被唤起**。

### 有效验证手段

1. **窗口 diff**：按 Win+S 前后各取一次可见窗口列表，用 `Compare-Object` 比对。结果为空，说明面板出现在另一套坐标或没被枚举到——此路先排除干扰。
2. **清屏建基线**：`taskkill /f /im SearchHost.exe`，把系统搜索的残留进程杀掉，确认屏幕右下角干净，再测。
3. **改用真实按键**：注入路径本来就触发不了原生搜索，必须用真实键盘事件才能测出真相。

> 教训：`SearchHost.exe` 是常驻的，之前看到的"搜索面板"很多是上一次的残留窗口，不杀干净会误判。

---

## 五、性能实测

本机 Win11 25H2 / build 26200 / Ryzen 平台：

| 指标 | 数值 |
|---|---|
| exe 体积 | 132,096 字节（129 KB） |
| 空闲内存 | 工作集 11.2 MB / 私有 2.6 MB |
| 面板展开后 | 工作集 18.5 MB / 私有 3.9 MB |
| 线程数 | 8 |
| 外部依赖 | 无 |

对照 WPF 方案：**211 MB**，差约 11 倍。详见 `WPF基线测试.md`。

---

## 六、工程上的三个坑

### 1. 窗口弹出来又被自己收起

首版窗口一显示就消失。原因是 `WM_ACTIVATE` 收到 `WA_INACTIVE` 时执行了隐藏逻辑，而窗口刚显示时必然先经历一次失活。

修法三件套：
- `AttachThreadInput` 到前台线程，强制抢前台权限
- **500 ms 失焦宽限期**：刚显示的窗口在宽限期内不响应失活
- `WS_EX_TOPMOST` 保证不被遮挡

### 2. 前台权限

Windows 不允许后台进程随意抢前台。必须 `AttachThreadInput(前台线程, 自己线程, true)`，拿完再 `SetForegroundWindow`。

### 3. 编译期细节

- `SystemParametersInfoW` 最后一个参数要 `SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)`，不能传裸 0
- `CreateWindowExW` 返回 `Result<HWND>`，匹配要写 `Ok(h) if !h.0.is_null()`
- `AttachThreadInput` / `GetCurrentThreadId` 在 `Win32::System::Threading`，不在 `WindowsAndMessaging`
- `kb.flags` 是 `KBDLLHOOKSTRUCT_FLAGS`，取位要 `.0 & 0x10`

---

## 七、可复用的结论

1. Win+S 抢不到注册权，只能走钩子。
2. 钩子只吞字母没用，**必须连 Win 一起扣住**。
3. 扣住 Win 的唯一安全还法是「延迟转发」，不是「直接吞」。
4. 补发键的豁免必须用自己的 `dwExtraInfo` 签名，不能用 `LLKHF_INJECTED`。
5. 排队验证系统 UI 是否被唤起前，先 `taskkill SearchHost.exe` 建立干净基线。
