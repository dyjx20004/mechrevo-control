# `mechrevo-control` v2 UI 实机巡检与非破坏性测试报告

> **巡检对象**：`D:\ai-work\mechrevo-control\target\release\mechrevo-control.exe`（commit `12a2d87`，`22.81 MB`）
> **巡检时间**：2026-12-22 16:18–16:51
> **安全核验**：全程未传 `--allow-write`；未点击 `dGPU 周期` / 校色应用 / 刷新率切换 / 开机自启；`target\release\logs\audit.jsonl` **不存在（实机 EC 写入 0 条）**；未修改任何 Rust 源码，未执行 `git commit` / `git push`。
> **截图目录**：会话 scratch 目录 `...\scratch\v2_shots\`（未写入 Git 仓库）。

---

## 1. 逐页巡检与功能测试结果

| 页面 / 场景 | 结果 | 关键实测数据与表现 | 截图文件 |
| :--- | :--- | :--- | :--- |
| **总览（深色）** | ⚠️ 通过（有 P1 数据源项） | `1240×800`（175% DPI 下 `2174×1454`）比例协调无截断；冲突横幅（`GCUService.exe, GCUBridge.exe`）清晰；GPU `57°C / 20.5W / 65% / 2640MHz / 2.1/8.0GB`、风扇 `2348/2369 RPM`、电池 `99% / 100.0% / 14次 / 29.9°C / 0.0W / 16.23V`、内存 `59.9% (18.8/31.3GB)`、`Fanxiang 41~43°C`、`YMTC` 优雅降级；**CPU 卡仍显示 `EC 候选` 而非 PDH Thermal Zone（见 P1-1）** | `01_overview_dark.png`, `diag_bottom.png` |
| **总览（浅色）** | ✅ 通过 | 视觉精致、层次与对比度极佳；Sparkline 随时间实时绘制 CPU 波动曲线 | `08_overview_light.png` |
| **性能 · 模式与功耗墙** | ✅ 通过 | 4 档卡片图标齐备；`PL1/PL2/PL4` 正常显示 `65/65/100 W`（未被非 Custom `0/0/0` 哨兵污染） | `02a_perf_modes.png` |
| **性能 · 16 档风扇曲线** | ✅ 通过（有 P2 细节） | `≥85°C / <75%` 红色禁区位置正确（右下角，未画反）；实时温度竖线与右侧 16 档表整齐 | `02b_perf_fancurve.png` |
| **性能 · 场景方案** | ✅ 通过 | 3 套内置方案（静音续航 / 均衡游戏 / 自定义低温满血）展示清晰，硬只读下 `一键应用` 正确置灰 | `02c_perf_profiles.png` |
| **显示与显卡** | ✅ 通过（有 P2 细节） | `240 Hz · 2560×1600`，7 档刷新率按钮；准确探测 `BOE0C8E_B025AA78FB65.icm`；RTX 4060 活跃与 `dGPU 周期` 提示清晰 | `03_display.png` |
| **键盘与热键** | ✅ 通过 | 单区背光柔和只读回显（`已开启 / 3/4 档 / R0 G0 B0` 已通过只读 EC 核实真值：`0x078C=0x60`, `RGB=[0,0,0]`）；WMI 热键状态 `监听中`、映射表整齐 | `04_keyboard.png` |
| **电池与电源** | ✅ 通过 | 6 格深度健康指标完整无空值（`100.0%`、`80.1/80.1Wh`、`29.9°C`、`14次`、`16.23V`、`0.0W`）；三档保护卡单行整齐不折行 | `05_battery.png` |
| **系统与设置 + 高级诊断** | ⚠️ 通过（有 P1 截断） | 硬件概览与开关齐全；「高级诊断」默认收起，点击 `> 展开诊断` 可正常展开（`live`, `0x19`, `NVML 已就绪`, OEM 冲突）；部分文本截断（见 P1-4） | `06_settings.png`, `diag_verified.png` |
| **硬只读写入锁弹窗** | ✅ 通过（有 P2 细节） | 命令行与 `一键复制启动命令`、`知道了` 排版清晰 | `07_writelock_modal.png` |
| **关闭窗口销毁入托盘** | ✅ 通过（内存偏高） | `WM_CLOSE` 后进程存活且 `HWND=0`（窗口已销毁入托盘）；稳态 `WS` `209.3 MB → 206.1 MB`、`PRIV` `223.4 MB → 219.2 MB`（未显著回落） | 命令行实测 |
| **`--mock` 模式交互回归** | ❌ 受阻（P1-2 / P1-3） | 能正确进入 `Mock`（`0x078C=0x62` 显示已关闭、`R50 G40 B40`、WMI `已降级`）且弹出「解锁硬件控制」快捷弹窗，但被真实 OEM 冲突提示干扰，且点击 `确认解锁硬件控制` 后顶栏仍停留在 `解锁控制`（未生成 `mock_audit.jsonl`），后续模式/风扇/方案写入回归未能展开 | `m01_mock_overview.png`, `m02_mock_unlock_dialog.png`, `m03_mock_after_unlock.png`, `m04_mock_perf.png` |

---

## 2. 发现的问题分级清单（供 `79f011c1` 精准修复）

### P0 阻断
- 本次实机硬只读巡检未发现崩溃、闪退、EC 误写或白屏阻断问题。

### P1 明显功能 / 数据 / 体验问题
1. **CPU 卡仍显示 `EC 候选` 而非 PDH Thermal Zone（已定位精确根因）**
   - **位置**：`crates/hw-core/src/sys.rs` `PdhQuery::open_thermal_zone()`（约第 201–204 行）
   - **现象**：总览页 CPU 卡右上角为黄色 `EC 候选`。
   - **实测根因**：代码使用了小写 `r"\Thermal Zone Information(\_tz.tz01)\Temperature"` 和 `r"\Thermal Zone Information(\_sb.ectz)\Temperature"`。本机实测 `PdhAddEnglishCounterW` 对小写路径返回 `0`，但 `PdhCollectQueryData` 返回 `0x800007D5 (PDH_NO_DATA)`，导致 `read_temp_c()` 恒返回 `None`。
   - **验证修复方向**：改为大写 `\_TZ.TZ01` / `\_SB.ECTZ`（本机实测 `collect=0x0, fmt=0x0, CStatus=0x0, val=335.0 K`），或直接读取 `High Precision Temperature` 除 10 减 273.15（实测 `3352.0 → 62.1°C`），最好配合通配符枚举实例名。

2. **`--mock` 模式仍调用真实 OEM 进程冲突检测**
   - **位置**：`crates/app-ui/src/main.rs`（约第 212–213 行）
   - **现象**：启动 `--mock` 时，因为本机运行着官方 `GCUService.exe / GCUBridge.exe`，顶栏持续出现琥珀色冲突横幅，解锁弹窗也提示“解锁后仍会拦截写入”。
   - **建议**：`opts.mock == true` 时注入空冲突检测器 `|| Ok(vec![])`（或单独加模拟开关），避免本机开着官方控制台时阻塞 Mock 模式全流程交互测试。

3. **`--mock` 快捷解锁弹窗点击 `确认解锁硬件控制` 后未生效**
   - **位置**：`crates/app-ui/src/components/write_lock_dialog.rs`（`wl-confirm-quick`）与 `crates/app-ui/src/app.rs`（`ConfirmUnlockQuick`）
   - **现象**：`m02` 中点击白底按钮 `确认解锁硬件控制` 正中心 `(1553, 984)` 后弹窗关闭，但顶栏仍显示 `解锁控制`，且指定 `--audit-path` 未生成 `mock_audit.jsonl`。
   - **建议**：排查 `ConfirmUnlockQuick` 与对话框关闭时序/回调生命周期（是否在 `close_dialog` 或 `wl_h.update` 之前窗口焦点/状态被重置或 `worker.send` 未达），确保点击后实际执行 `SetWriteLock` 并写审计记录；修复后补测 `--mock` 下模式切换、Custom PL、风扇曲线与场景方案应用。

4. **「系统与设置」硬件概览与诊断路径文本截断**
   - **位置**：`crates/app-ui/src/views/settings.rs`
   - **现象**：`处理器 (CPU)` 截断为 `AMD Ryzen 7 8845H w/ Radeon 780M Graphics (3.79...`；`NVMe 存储` 截断为 `#0 Fanxiang S500Pro 1TB (41°C) · #1 YMTC PC41Q-1T...`；`审计日志路径` 截断为 `D:\ai-work\mechrevo-control\target\release\lo...`。
   - **建议**：长字段允许自动换行或改为单列 KV 行展示（双盘各占一行）。

### P2 细节打磨
1. **「性能 · 模式与功耗墙」**：右侧 3 个快捷模板按钮文字贴边偏紧，建议增加水平内边距与间距；`PL4` 滑块到达 `100 W` 时圆点紧贴右边缘轻微贴边；滑块轨道全白较素，可改用 `--accent` 强调色。
2. **「性能 · 16 档风扇曲线」**：`1240×800` 默认高度下右侧 16 档表格底部 `15` 档紧贴卡片下边；`20°C` 与 `0%` 标签挨得过近；红色 `≥85°C` 禁区矩形右边缘贴画布边界缺少闭合描边。
3. **「显示与显卡」**：右卡正文末尾 `成）。` 孤字换行；总览 Hero 栏刷新率按钮在硬只读模式下未区分视觉状态（建议加小提示说明“刷新率不受 EC 只读锁限制”或保持统一说明）。
4. **「总览」**：Hero 栏 `均衡游戏` 旁 `只读观察中` 胶囊文字垂直略偏上；左上角窗口标题栏图标边缘略糊。
5. **「硬只读写入锁弹窗」**：启动命令 `mechrevo-control.exe` 从连字符处断行（`mechrevo-` / `control.exe`），可微调弹窗宽度或字号让命令完整单行显示；背景遮罩可略加深。
6. **托盘驻留内存观察**：关闭窗口销毁入托盘后 `WS` 仅从 `209.3 MB` 降至 `206.1 MB`（`PRIV 223.4 → 219.2 MB`），与 `<40 MB` 轻量化目标仍有差距，后续可专项排查 GPUI / D3D11 资源释放时机。
7. **未验证说明**：本次因 P1-3 阻断未能自动完成 `--mock` 的模式切换 / PL 应用 / 风扇曲线写入 / 场景方案应用回归；「系统与设置 → 高级诊断」下半屏（协议矩阵与审计日志表）未截取到完整滚动视图。

---

## 3. 收尾状态
- 已终止 `--mock` 测试实例，已将 `ui.json` 恢复为深色主题 + `overview` 默认页。
- 已通过 `explorer.exe` 独立拉起干净的**真机硬只读版** `mechrevo-control.exe` 留在桌面供用户亲自预览。
- 实机审计写入核验：`target\release\logs\audit.jsonl` 不存在（**EC 写入 = 0 条**）。
