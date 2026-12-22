# 官方「机械革命电竞控制台」（v5.17.51.48）界面与功能只读清点报告

> **采集时间**：2026-12-22
> **采集方式**：严格只读遍历本机已打开窗口（`ApplicationFrameHost.exe`, `pid=25264`, `window_id=264630`, 标题 `机械革命电竞控制台`），仅点击导航项与滚动条；**未点击任何开关、滑块、应用/重置/重启按钮**，结束后已切回首页。
> **佐证来源**：`ControlCenter3_5.17.51.48_x64__wrbgcf7aesyd8\Strings_Json\zh-cn.json`、`AiStoneService\MyControlCenter\*` 配置文件与目录清单。
> **UIA 限制说明**：官方 UWP 的自定义 `ToggleSwitch` 未暴露独立 UIA 节点，因此部分开关项无法通过 UIA 读取当前开/关布尔值；部分 `Slider` 未暴露 `range` 属性（均在文中如实标注，不做猜测）。

---

## 0. 导航结构与交互特点总览

- **架构**：首页 6 大入口卡片 + 顶置 `搜索`（`AutoSuggestBox`）→ 进入模块后为 **左侧二级导航栏（`MenuItemsHost`）+ 右侧内容滚动区**，左上角 `主页` 返回首页。
- **显著体验痛点**：
  1. **层级偏深、跨模块切换繁琐**：不同模块之间无法直接切换，必须先点 `主页` 再进下一个模块。
  2. **模式联动隐藏严重**：在「均衡模式」下，「性能」模块里的 `风扇控制`、`自定义模式` 左侧菜单项直接隐藏（UIA `Custom`，坐标 `(0,0)`），且模式页 `Profile-1` 下拉框与命名框禁用；用户**无法在不先切模式的前提下预览/编辑风扇曲线或功耗墙**。
  3. **自定义控件无障碍/状态可读性差**：所有 `ToggleSwitch` 未暴露 UIA 节点（`快速切换`、`Windows 设备`、`双显三模`、`键盘背光` 开关等）；部分文本标签甚至混用中英文（`WIFI开关`、`dGPU 周期`、`Auto Detect System Language`、`Quick Info`）。
  4. **隐藏残留菜单过多**：「灯光设置」与「常规设置」中存在大量 `Custom` 未启用占位项（本机不支持的海岸灯带、Logo 灯效、四区/单键键盘、水冷等）。

---

## 1. 常规设置

左侧可见 3 个子页签（另有 6 个隐藏 `Custom` 占位项：`双显三模设置(OLD)`、`游戏中信息显示`、`首选项设置`、`触摸板`、`快速改键`、`主题色`）。

### 1.1 快速切换（`Switch_NavViewItem`）
| 控件名称 | 说明文案 | 类型 / 当前状态 |
| :--- | :--- | :--- |
| `Win键锁定` | 单击Off启用Win键，单击On禁用Win键。 | 开关（UIA 未暴露当前值） |
| `关闭OSD显示` | 关闭功能键的图片提示。 | 开关（UIA 未暴露当前值） |
| `数字键盘锁定` | 单击On以锁定数字键盘，单击Off以解锁数字键盘。 | 开关（UIA 未暴露当前值） |
| `功能键锁定` | 开启主要/辅助功能行分配的切换功能键锁定。 | 开关（UIA 未暴露当前值） |
| `关机下使用USB给电` | 电池模式下可在关机或休眠状态下支持USB给电，但不支持所有手机机型充电。 | 开关（UIA 未暴露当前值） |
| `来电自动开机` | 开启开关后在关机状态下，由未充电状态改变为充电状态时自动开机（保持充电状态关机不会自动开机）。 | 开关（UIA 未暴露当前值） |

### 1.2 Windows 设备（`WindowsSwitch_NavViewItem`）
| 控件名称 | 说明文案 | 类型 / 当前状态 |
| :--- | :--- | :--- |
| `WIFI开关` | 选择"打开"以启用 WIFI，选择"关闭"以禁用 WIFI。 | 开关（UIA 未暴露当前值） |
| `蓝牙开关` | 选择"打开"以启用蓝牙，选择"关闭"禁用蓝牙。 | 开关（UIA 未暴露当前值） |
| `网络摄像头开关` | 选择"打开"以启用网络摄像头，选择"关闭"禁用网络摄像头。 | 开关（UIA 未暴露当前值；注册表 `ECWebCamSwitch=1`） |
| `触摸板开关` | 选择"打开"以启用触摸板，选择"关闭"以禁用触摸板。 | 开关（UIA 未暴露当前值） |

> 注：未见单独的麦克风开关、小键盘开关（小键盘锁定放在「快速切换」）或开机音效开关。

### 1.3 双显三模设置（`DgpuSwitchView_NavViewItem`）
- **分组一：`显卡模式设置：`**
  - 单选组：`独显直连`（未选） / **`混合输出`（当前选中）** / `核显模式`（未选）
  - 按钮：`dGPU 周期`（`ApplyBtn`）——说明：在设备管理器中禁用并重新启用 dGPU，强制释放/休眠独显。
  - 开关：`显示器断开时自动循环`（UIA 未暴露值）
  - 开关：`充电器断开时自动循环`（UIA 未暴露值）
- **分组二：`屏幕刷新率 :`**（原厂把刷新率放在这里，而非「显示设置」）
  - 开关：`自动刷新率`（“在 DC 模式下自动应用最低刷新率。”；`GPUPowerSavingSettings.json` 显示 `DC_HZ=false`）
  - 组合框：`手动调节刷新率` / `选择刷新率 (HZ)`（`HCombox`），**当前值 `240`**；由 `GPUPowerSavingSettings.json` 佐证可选列表为 `["60", "240", "120", "100", "75"]`（`currentHZ=240`）。

---

## 2. 性能

左侧可见 1 个子页签 `模式选择`；以下 4 项为隐藏 `Custom` 项（**当前 `均衡模式` 下不可见/不可进入**）：
- `风扇控制`（`FanSettings_NavViewItem`）
- `自定义模式`（`OverClockSettings_NavViewItem`）
- `性能配置文件绑定`（`GaingProfileBindingView_NavViewItem`）
- `液体冷却系统控制`（`LiquidCoolingSettings_NavViewItem`，本机 `LiquidCoolingSupport=0`）

### 2.1 模式选择（`ModeSelectings_NavViewItem`）
- 当前生效指示：**`均衡模式`**
- 4 档模式卡片：
  1. `办公模式` — “静音控温，续航表现更持久，适合办公使用。”
  2. `均衡模式`（**当前**） — “性能均衡，可应对大部分游戏和工作使用。”
  3. `狂暴模式` — “性能爆发，极速释放，适合应对高性能需求使用。”
  4. `自定义模式` — “开放式调节，比狂暴更强劲，比办公更静音。”
- 自定义配置栏（当前均 `enabled=false`）：
  - 下拉框 `CustomCombox`：当前 `Profile-1`
  - 输入框 `EditProfleName`：占位/名称 `自定义`
  - 按钮：`确定`（`EditSubmit`）

### 2.2 自定义模式 / 风扇控制（隐藏态，未切换模式触发，仅由 `zh-cn.json` + 注册表 + `UserFanTables` 佐证）
> 为严守只读红线，本次**未点击切换至自定义模式**，因此以下精确控件可见性与滑块数值范围尚未从 UI 实测，待人工切至自定义模式时再复核。

- **注册表 `SMAPCTable` 佐证基线**：`PL1=90`, `PL2=90`, `PL4=100`, `TccOffset=100`, `ConfigurableTGP=0`, `DynamicBoost=25`, `DefaultTGP=115`；`ItemSupport` 中 `OcSettingsSupport=1`, `FanSettingsSupport=1`, `RamFan1p5Support=1`, `FanBoostBtnSupport=0`。
- **`Strings_Json/zh-cn.json` 含有的相关词条（不代表本机全部可见）**：
  - **CPU 功耗/温度**：`长时运行功耗墙 (PL1)`、`短时运行功耗墙 (PL2)`、`瞬时高负载功耗墙 (PL4)`、`开启CPU温度墙 / CPU温度墙 (TccOffset)`（另有 AMD 键 `SPL / sPPT / fPPT / Tj Max` 及电压/频率偏移与内存超频词条）。
  - **GPU 功耗/温度/超频**：`开启 ConfigurableTGP`、`开启 Dynamic Boost / 动态提升`、`Total Processing Power Target`、`GPU温度墙`、`显卡核心频率`、`显存频率`、`耳语模式 2.0`（安静/更安静/均衡/首选最低帧数）。
  - **风扇控制**：`风扇强冷`、`开启风扇独立输出`、`风扇转换灵敏度`、`风扇转速`、`风扇状态`、`储存`。`UserFanTables/` 含 `DefaultFanTable_{Office,Gaming,Turbo}.json` 及 `M1T1..M4T5.json` 多组预设表（每表 16 档 `{ID, UpT, DownT, Duty}`）。

---

## 3. 灯光设置

左侧可见 2 个子页签（另有 15 个隐藏 `Custom` 占位项：`SingleColorKeyboard`、`Keyboard`、`KeyboardCustom`、`NightModeSettings`、`ECLightbar`、`SmartLightbar*`、`Logo灯效`、`LightBarCustom` 等，符合本机 `KeyboardType=1, LightbarSupport=0`）。

### 3.1 灯效睡眠时间（`LightingTimerSetting_NavViewItem`）
- 说明：`键盘和鼠标不活动一定时间后，将键盘背光和LED灯条置于睡眠状态。`
- 控件：下拉框 `TimerCombox`，**当前显示 `不关闭`**（未展开下拉以保持零交互风险）。

### 3.2 键盘背光（`SingleZoneKeyboard_NavViewItem`）
| 控件名称 | 说明 / ID | 类型 / 当前状态 |
| :--- | :--- | :--- |
| `键盘背光` | 开启或关闭键盘灯效。 | 开关（UIA 未暴露当前值） |
| `恢复默认` | 重置键盘背光 | 按钮 |
| `亮度` | `LightSlider` | 滑块（UIA 未暴露当前值与范围；参考协议为 0~4 级） |

> 注：本页未见呼吸/流光等动态灯效模式切换、充电/插电灯效或单区 RGB 拾色控件出现在 UIA 树上（不排除色盘为自绘控件未被 UIA 枚举，后续可肉眼核对）。

---

## 4. 电池

左侧可见 2 个子页签（另有 1 个隐藏 `Custom` 项：`Type-C 模式`，对应 `TypeCSupport=0`）。

### 4.1 电池健康（`SmartMode_NavViewItem`）
- 控件：下拉框 `BatteryModeCombox`，**当前选中 `平衡模式`**（对应 `HealthProtectionStatus=1`）。
- 三档说明（无自定义充放电百分比阈值控件）：
  1. `长效模式` — “适合很长时间使用电池工作的环境。”
  2. `平衡模式`（**当前**） — “偶而会携带电脑工作，且不需要多余靠电池供电。”
  3. `工作站模式` — “如果很容易接续适配器工作，无携带电脑外出工作的需求，强烈建议使用此模式，延长电池的寿命。”

### 4.2 电池状态（`BatteryStatus_NavViewItem`）
仅展示 **2 项只读指标**：
- `现在电量`：`100 %`
- `剩余时间`：`--`

> **对比亮点**：官方未展示设计容量、满充容量、健康度、循环次数、充放电功率、电压、温度等字段（`mechrevo-control` 具备明显超越空间）。

---

## 5. 显示设置

左侧可见 2 个子页签（另有 3 个隐藏 `Custom` 项：`Quick Info`、`色彩管理`、`Animation Background`）。

### 5.1 显示功能（`Displayfunctions_NavViewItem`）
- 分组：**`色彩增强`**（**当前整个分组所有控件均为 `enabled=false` 禁用态**，因 `DisplayTable.json` 中 `DisplaySwitch=false`）
  - 下拉框 `效果`（`DisplayModeCombox`）：当前 **`多彩模式`**（由 `DisplayTable.json` 佐证共 6 档：`VibrantMode / InternetMode / VideoMode / LowBlueMode / CinemaMode / PhotoMode`）
  - 按钮：`恢复默认`（`RestoreBtn`, `enabled=false`）
  - 7 个滑块（全部 `enabled=false`，UIA 未暴露范围/步长）：
    - `亮度`（`BrightSlider`）
    - `色温`（`ColorTempSlider`）
    - `颜色饱和度`（`VibrantSlider`）
    - `伽玛`（`GammaSlider`）
    - `红色`（`RedSlider`）
    - `绿色`（`GreenSlider`）
    - `蓝色`（`BlueSlider`）

> 注：未见单独的屏幕过驱 / OD / 护眼开关（低蓝光作为 `LowBlueMode` 归入色彩增强模式列表；刷新率切换位于「常规设置 → 双显三模设置」）。

### 5.2 色彩校正（`Calibration_NavViewItem`）
- 标题：`色彩管理` — “与此设备关联的颜色配置文件”
- 状态文本：**`成功`**（对应 `AssociateColorProfileResult=1` 与 `ICCProfile\BOE0C8E_B025AA78FB65.icm`）
- 按钮：`标准`、`校准`（无 ICC 列表下拉框）

---

## 6. 设备信息

左侧全部 3 个子页签均可见，无隐藏占位项。

### 6.1 系统信息（`Information_NavViewItem`）
| 分组 | 字段 / 实机显示值 |
| :--- | :--- |
| `CPU信息` | `AMD Ryzen 7 8845H w/ Radeon 780M Graphics,3801 Mhz`；`8 Core(s),16 Logical Processor(s)` |
| `GPU信息` | 列出 4 个适配器（含 `GameViewer` / `MuMu` 虚拟显卡、`AMD Radeon 780M`、`RTX 4060 Laptop GPU`）；`GPU核心频率`（实时跳动 `2505~2640 MHz`）、`显存频率`（`8000 MHz`） |
| `内存信息` | `共计` `31.3 GB`、`已使用` `17.1 GB` |
| `储存装置信息` | 双盘分别列出：`Fanxiang S500Pro 1TB`（使用次数 `558 次`、使用时间 `556 日 23 时`、接口 `NVM Express`）；`YMTC PC41Q-1TB-B`（使用次数 `569 次`、使用时间 `236 日 13 时`、接口 `NVM Express`） |

> 注：未展示 BIOS 版本、EC 版本、主板型号、序列号、OS 版本或网卡信息。

### 6.2 系统监控（`Monitor_NavViewItem`）
全部为**环形仪表盘（`radialGuge`）实时数值**，无历史折线图：
- `处理器`：使用率（`29 %`）、温度（`60 °C`）
- `显卡`：使用率（`38 %`）、温度（`57 °C`）
- `内存`：使用率（`55 %`）
- `SSD`：`1` 温度（`41 °C`）、`2` 温度（`38 °C`）
- `风扇转速`：处理器（**百分比 `35 %`，非 RPM！**）、显卡（**百分比 `35 %`，非 RPM！**）

> 注：无功耗（W）、无频率实时监控、无显存占用、无 RPM 数值、无趋势图。

### 6.3 关于（`About_NavViewItem`）
- `语言` 下拉框（`Language_Combox`）：当前 `zh-cn`
- 复选框：`Auto Detect System Language`（未勾选）
- `版本`：`5.17.51.48`
- `在线更新`：按钮 `检查更新` + 提示 `固件或软件在线更新`

---

## 7. `AiStoneService\MyControlCenter\` 关键文件清单（只读）

### 7.1 根目录关键可执行文件与 DLL
| 文件名 | 大小 | 用途推测（按文件名） |
| :--- | :--- | :--- |
| `GCUService.exe` | 14.5 MB | 核心控制后台服务（v1.0.2.70） |
| `GCUUtil.exe` | 35 KB | 辅助工具 |
| `BIOS_OTA.exe` | 11.7 MB | BIOS 在线刷写（`mechrevo-control` **严禁实现/调用**） |
| `OSDTpDetect.exe` | 525 KB | OSD / 触摸板检测 |
| `ACPIDriverDll.dll` | 4.1 MB | ACPIDriver 封装库 |
| `DisplayInfo.dll` | 2.5 MB | 显示器/刷新率/色温控制库 |
| `GPUInfoDLL.dll` | 2.6 MB | GPU 遥测库 |
| `NVControlSetting.dll` | 2.8 MB | NVIDIA 控制/超频/TGP 设置库 |
| `UWDiskInfo.dll` | 2.8 MB | SSD SMART（温度/通电次数/时间）读取库 |
| `UWAirplane.dll` | 134 KB | 飞行模式/无线设备开关库 |
| `UEFI_Firmware.dll` | 134 KB | UEFI 固件变量（如独显直连/来电自启等） |
| `IntelOverclockingSDK.dll` | 735 KB | Intel 超频 SDK（本机为 AMD 平台） |
| `RegistryUtils.dll` | 35 KB | 注册表工具 |
| `EntityFramework*.dll` / `System.Management.Automation.dll` | — | .NET 运行/数据库/PowerShell 依赖 |

### 7.2 关键配置子目录
- `UserFanTables/`：包含 `DefaultFanTable_{Office,Gaming,Turbo}.json`、`M1T1..M4T5.json`（20 份预设表）及 `PH4AQE3/`、`PH4AQxx/` 机型子表；JSON 结构为 `{Activated, Name, FanControlRespective, CpuTemp_DefaultMaxLevel, GpuTemp_DefaultMaxLevel, CPU[16], GPU[16]}`。
- `ICCProfile/`：`BOE0C8E_B025AA78FB65.icm`（20,248 B，本机实际有效校色文件），其余 7 个 `BOE0C8E_*` / `XMIC004_*` 均为 0 B 占位文件。
- `DisplayProfile/DisplayTable.json`：`DisplaySwitch=false`，`CurrentSelectName="VibrantMode"`，内置 6 套预设（`Vibrant/Internet/Video/LowBlue/Cinema/Photo`）。
- `GPUPowerSavingSettings/GPUPowerSavingSettings.json`：`DC_HZ=false`, `MODE_HZ=false`, `DisconnectMonitor=false`, `DC_Once=false`, `currentHZ=240`, `currentHZList=["60","240","120","100","75"]`。
- `KeyboardManager/settings.json`：改键配置（本机未启用菜单）。
- `AppSettings/`：`AppProfileBinding.json`、`GamingMonitor.json`、`KeyboardManager.json`（另 `AppProfileBindingPowerSaving.json` 为 0 B）。
- 空/0 B 占位：`BTSavingSettings/BTSavingSettings.json`、`LCSavingSettings/LCSavingSettings.json`、`GamingMonitor/Config/configs.json`。
- 其他子目录：`Command/`、`LiquidHWOC/`、`UserPofiles/`（注意原厂拼写如此）。
