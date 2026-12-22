# 机械革命电竞控制台 `5.17.51.48` 定向静态差分报告（相对 `5.17.51.27` 基线）

> **分析模式**：纯只读静态分析（REA 7.1.0 + `7z.exe` 解包 `.msixbundle` + 本机只读 EC / WMI 核实）。  
> **安全声明**：未运行 `ControlCenter_5.17.51.48_Mechrevo.exe` 或 `Install.ps1`，未改动任何系统/OEM 服务或注册表，未向 EC 写入任何字节，未修改 `crates/` 代码，未提交 Git。  
> **解包临时目录**：均置于会话 scratch 目录（未污染 Git 工作区）。

---

## 1. 分析样本版本、SHA-256 与分析边界

| 文件 | 版本 / 格式 | 大小 (Bytes) | SHA-256 | 保护 / 可读性边界 |
| :--- | :--- | ---: | :--- | :--- |
| [ControlCenter_5.17.51.48_Mechrevo.exe](file:///D:/360%E6%9E%81%E9%80%9F%E6%B5%8F%E8%A7%88%E5%99%A8X%E4%B8%8B%E8%BD%BD/ControlCenter_5.17.51.48_Mechrevo/ControlCenter_5.17.51.48_Mechrevo.exe) | `5.17.51.48`（Inno Setup 32-bit SFX） | `179,104,088` | `8dbee99230f3a6e4cd174468b1568fec560002d83a07dd4d870283fa3cc60a72` | **未运行、未强拆 SFX**；通过注册表与 PreinstallKit 哈希证实本机已安装同版 |
| `PreinstallKit\GamingCenter3_Cross.UWP_5.17.51.48_x64.msixbundle` | `5.17.51.48`（Zip64 MSIXBundle） | `48,235,722` | `29b1d82766cc4239874ae19d7dac1299c8e1cba15aa3621ad87c6431ea3a9dca` | 与安装目录 `C:\Program Files\OEM\机械革命电竞控制台\PreinstallKit\...` **SHA-256 完全一致** |
| `C:\Program Files\OEM\机械革命电竞控制台\AiStoneService\MyControlCenter\GCUService.exe` | `FileVersion 1.0.2.70`（`.NET Framework 4.8`, x64, `MVID 547ce581-ec90-4a1c-b03e-619d87cc2958`） | `14,509,616` | `0aa7fddd41d92da08ccd8430b2cfd75a476c15bc267fb0efe2396146df124d65` | **托管方法体加壳保护**：元数据/类型/方法名/签名/`Define.*` 常量完全明文；但核心类 **153/164（G1）** 与 **165/174（G2）** 个方法的 RVA 均指向共享加密/桩 `0x7B6398`，`#US` 字符串亦被混淆 |
| `app\GamingCenter3_Cross.dll`（从 `.msixbundle` 解出） | UWP .NET Native 原生 x64 PE | `28,942,336` | `62c580fc830b2199f0ee9ebb54f4bdaa4520213cf3e3ec8381bc595123b6679d` | 无 CLI 目录；仅提取 ASCII 符号/本地化键字符串佐证 |
| `app\Win32\SystrayComponent.exe`（从 `.msixbundle` 解出） | .NET Framework x64 托管程序集 | `2,240,736` | `8dc3b9a555371e93e005fb2a89ff9a9e3c736508694367df197adb7c81bddca0` | **未加壳**；REA 完整提取 70 类型、517 方法、2082 调用边与全部 249 条字符串 |
| 参考基线：`GCUService.exe`（旧文档记录） | `v5.17.51.27` | — | `0630ae53a5a2fb616d7b51b38e34a3520dedb2024c759fd82628c472d3813cf5` | 来自 [gm5hg0a-hardware-protocol.md](file:///d:/ai-work/mechrevo-control/docs/gm5hg0a-hardware-protocol.md)（A0 ILSpy 反编译） |

**安装版本确认（只读查注册表）**：
- `HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{6ea3ce12-b991-4b65-9f8d-b148eaaecd87}_is1`：`DisplayName = 机械革命电竞控制台 Service`，`DisplayVersion = 5.17.51.48`，`InstallLocation = C:\Program Files\OEM\机械革命电竞控制台\`。
- `UserFanTables/` 目录中不包含 `GM5HG0A` 或 `IDA` 子目录（仅含 `PH4*` / `PH6*` 模具默认表）。
- `HKLM:\SOFTWARE\OEM\GamingCenter2\ItemSupport` 关键开关（本机）：
  - `BIOS_PROJECT_ID = IDA`, `IsAMDPlatform = 1`, `IsNvGpu = 1`
  - `RamFan1p5Support = 1`, `TurboModeSupport = 1`, `FanSettingsSupport = 1`, `OcSettingsSupport = 1`
  - `DGpuDirectConnectionSupport = 1`, `ColorCalibrationSupport = 1`, `AcRecoverySwitchSupport = 1`, `NumPadSupport = 1`
  - `KeyboardSupport = 1`, `KeyboardType = 1`（单区 EC RGB）
  - `LightbarSupport = 0`, `RGBLightbarSupport = 0`, `LiquidCoolingSupport = 0`, `TypeCSupport = 0`, `FanBoostBtnSupport = 0`

---

## 2. 四个定向问题的核查结论

### 问题 1：电池温度 `0x04A2` 与 CPU 温度读取方式

#### 1A. `0x04A2`（本机之前显示 `214 °C`）真相
- **【已证实】**：`0x04A2` 在 `.48` `Define.ECSpec` 中仍定义为 **`ecBt1Temperature = 1186 (0x04A2)`**，且邻近未在 `ECSpec` 单独命名的 `0x04A3` 与其组成 **16 位小端（LE）无符号整数，单位为 `0.1 K`（SMBus/SBS `Temperature()` 标准格式）**！
  - 本机只读实测（两次采样一致）：
    - `EC[0x04A2] = 204 (0xCC)`、`EC[0x04A3] = 11 (0x0B)`
    - 16 位小端拼接：`u16::from_le_bytes([0xCC, 0x0B]) = 0x0BCC = 3020`
    - 换算摄氏度：`3020 / 10.0 - 273.15 = 28.85 °C`
  - 反推先前截图中显示的 `214`（`0xD6`）：`(0x0B << 8) | 0xD6 = 0x0BD6 = 3030` → **`29.85 °C`**！
  - **Bug 根因**：当前 `hw-core` 只读了单字节 `0x04A2` 并直接当摄氏度输出，漏读高字节 `0x04A3` 也未做 `raw / 10.0 - 273.15` 换算。
- **附带已证实**：`0x04A6 = 14 (0x0E)`、`0x04A7 = 0 (0x00)` 对应 `ADDR_EC_BT1CycleCount_BYTE1/2`，**也是 16 位小端 = 14 次电池循环**；`0x04AB = 99 (0x63)` 为 `ecBt1RSOC`（当前剩余电量 99%，与 `Win32_Battery` / `BatteryStatus` 吻合）。
- **【未证实（因壳边界）】**：无法从加壳的 `.48` `BatteryInfo` 方法体直接确认原厂读取公式；但 `u16_le(0x04A2, 0x04A3) / 10.0 - 273.15` 与 SBS 电池规范及实机室温高度吻合（可额外与 Windows `BatteryStatus` / `0x04A3` 动态温升交叉复核）。

#### 1B. AMD（Ryzen 7 8845H / GM5HG0A）CPU 温度读取方式
- **【已证实（静态符号层）】**：
  - `.48` 的 `Define.ECSpec` 与 `Define.RamFan1p5_ECSpec` 中均**无** `0x043E (1086)` 或 `0x044F (1103)` 常量定义。
  - `MyControlCenter.CPUInfo` 类仍仅保留 5 个方法：`GetTInstance`、`GetCPUTemperature`、`GetCPUUsage`、`GetCPUUsageforCPUGPUCombine`、`GetDiskUsage`（方法签名与 `.27` 一致，未新增 EC 温度读取方法）。
- **【已证实（实机只读对照）】**：在同一时刻（连续 2 次采样间隔 1.5s）读取：
  - `EC[0x043E] = 61`、`EC[0x044F] = 55`
  - Windows `\Thermal Zone Information(*)\Temperature`：`\_sb.ectz = 334 K (60.8 °C)`、`\_tz.tz01 = 334 K (60.8 °C)`。
  - **两者差值仅 `0.2 °C`**，说明 `0x043E` 与 ACPI `\_sb.ectz` / `\_tz.tz01` 高度相关。
- **【未证实（因壳边界）】**：`.48` 中 `CPUInfo.GetCPUTemperature` RVA 为共享桩 `0x7B6398`，无法从 `.48` CIL 重新证实它内部是否仍调用 `Thermal Zone Information\Temperature`；但在基线 `.27` 已实证原厂走 Windows `Thermal Zone` 计数器（减 `273.2`）。
- **【建议】**：UI 优先读取 Windows `Thermal Zone`（`\_tz.tz01` 或 `\_sb.ectz`）作为主来源（与原厂 `.27` 口径一致），并保留 `0x043E` 作为只读对照字段；`0x044F` 继续作为 GPU 温度 D3Cold 休眠降级候选（`UNVERIFIED`），绝不写入任何温度寄存器。

---

### 问题 2：单区键盘背光（`SingleZone`：`0x078C` / `0x0767` / `0x0769..0x076B`）

- **【已证实（元数据与常量层）】**：
  - 寄存器常量与 `.27` 完全一致：`ADDR_SINGLEKBL_ENABLE = 0x078C`、`ADDR_TRIGGER_BYTE = 0x0767`、`ADDR_RGBKB_LEVEL_R/G/B = 0x0769 / 0x076A / 0x076B`、`ADDR_RGBKB_LEVEL_DEFAULT_R/G/B = 0x076C..0x076E`、`ADDR_SINGLEKBL_SUPPORTPOWER = 0x078E`。
  - `MyControlCenter.MyRgbKeyboard.SingleZone` 全部核心方法名未变：`SetPowerStatus`、`SetPowerDisable_EC`、`SetBrightness_EC`、`ConvertToLevel`、`RGBValueToLevel`、`SetRGBLevel`、`ReadECRAM`、`WriteECRAM`。
- **【已证实（新的实机只读证据）】**：
  - 此前文档记录：`0x078C = 0x62`（`0b0110_0010`：`Bits7:5=0b011(3)`, **`Bit4=0`**, `Bit1=1(Off)`）。
  - **本轮只读实测**：**`0x078C = 0x60`**（`0b0110_0000`：`Bits7:5=0b011(3)`, **`Bit4=0`**, **`Bit1=0(On)`**）。
  - 两次状态之间 `Bit1` 从 `1` 变为 `0`，而 **`Bit4` 始终为 `0`**。
- **【未证实 / 推测】**：
  - 因 `.48` `SingleZone.*` 均指向保护桩 `0x7B6398`，无法从 `.48` 字节码确认 `SetBrightness_EC` 是否仍强置 `Bit4=1`。
  - 【推测】实机观测强烈支持：**EC 固件在消费完 `Bit4=1`（变更有效/锁存触发位）后会自动将 `Bit4` 清零，或日常使用中并未由原厂单区路径置位**；但单凭只读快照仍不能验证写后可逆行为。
  - **安全结论**：**继续保持 `0x078C`、`0x0767`、`0x0769..0x076B` 为 `UNVERIFIED` 并永久拦截写入**，直到后续由人工单步测试确认。

---

### 问题 3：`RamFan1p5` 与核心控制协议差分（`.27 → .48`）

| 寄存器 / 模块 | `.48` 核实结果（`Define.ECSpec` / `RamFan1p5_ECSpec` / 类型签名） | 相对 `.27` 变化 | 状态 |
| :--- | :--- | :--- | :--- |
| `0x0740` (`ProjectID`) | `ADDR_PROJECT_ID_BYTE = 1856 (0x0740)`，实机 `0x19 (25)` | 无变化 | **已证实（常量+实机）** |
| `0x0464/0x0465` (CPU RPM) | `ADDR_EC_MAIN_FAN_RPM_BYTE1/2 = 0x0464 / 0x0465` | 无变化 | **已证实** |
| `0x046C/0x046B` (GPU RPM) | `ADDR_EC_SECOND_FAN_RPM_BYTE1/2 = 0x046C / 0x046B`（仍为非连续降序） | 无变化 | **已证实** |
| `0x0751` / `0x0726` (模式/强冷) | `ADDR_MAFAN_CONTROL_BYTE = 0x0751`、`ADDR_AP_OEM_BYTE9 = 0x0726`；实机 `0x0751=0x00`, `0x0726=0x00` | 无变化 | **已证实（常量）；方法体加壳未重证** |
| `0x0783..0x0785` (PL1/PL2/PL4) | `ADDR_PL1/PL2/PL4_SETTING_VALUE = 0x0783/0x0784/0x0785`；实机非 Custom 时全为 **`0x00`**（印证 `.27` 哨兵口径：交还 EC 内置预设） | 无变化 | **已证实（常量+实机）** |
| `0x07C6` (`RamFan1p5` 开关) | `ADDR_AP_OEM_BYTE6 = 0x07C6`；`MyFanTableCtrl.SetFanControlByRamFan1p5` 仍在 | 无变化（注意本轮实机此刻读出 `0x07C6=0x00`，此前测试截图为 `0x04`，说明原厂/BIOS 会按状态切换该位） | **已证实（常量+签名）；方法体加壳未重证** |
| `0x07A6` (电池健康保护) | `ADDR_AP_OEM_BYTE4 = 0x07A6`；`BatteryProtection2` 方法未变；实机 `0x07A6 = 0x09`（`Bit4=0, Bit5=0` → `High`，同时 **`Bit0=1, Bit3=1`**，严禁整字节覆盖！） | 无变化 | **已证实（常量+实机）** |
| `0x07B9` / `0x07D0` (精细阈值) | `ADDR_BATTERY_CHARGE_LIMIT_UP = 0x07B9`、`DOWN = 0x07D0`；实机均为 `0x00`（`BatteryProtection2` 已有 `Set/ReadBatteryChargingLimit_Up/Down`） | 无变化 | **已证实（常量+签名）；实机未启用** |
| `0x0F00..0x0F5F` (16 档风扇表) | `CPU_UP/DOWN/DUTY = 0x0F00/0x0F10/0x0F20`，`GPU_UP/DOWN/DUTY = 0x0F30/0x0F40/0x0F50`，`STATUS1/STATUS2/CTRL = 0x0F5D/0x0F5E/0x0F5F` | 无变化 | **已证实（常量+签名）** |
| 安全保护方法 | `MyFanManager_RamFan1p5` 保留 `GetFanSafetyProtectStatus`、`SkipOfficeModeSafetyProtect`、`DetectErrorFanTable`、`DetectBsodFromEventLog`、`DetectRecoveryFlagFromBiosVariable`、`SetCpuTccOffset` | 方法集与 `.27` 基线一致 | **已证实（符号层）；方法体加壳未重证** |
| `0x07AB` (`MyFanCCI_Mode_Index`) | `Define.ECSpec` 仍有常量，仅旧管理器路径用 | 无变化（本机继续禁止写入） | **已证实（常量）；继续拦截** |

> **关键诚实声明**：由于 `.48` 版 `GCUService.exe` 的核心方法体被保护壳替换至 `0x7B6398`，**本次静态分析未能重新反编译 `.48` 的方法体 CIL 逻辑**。但所有 `ECSpec` / `RamFan1p5_ECSpec` 寄存器地址、类名、方法签名以及本机实读值均与 `.27` 基线高度一致，未发现地址迁移或新增强制寄存器。`hw-core` 当前协议实现与安全护栏（含 `0x07A6`/`0x07C6` 读改写、`0x07AB` 拦截）仍然完全适用。

---

### 问题 4：`.48` 实用功能与 UI / 托盘盘点（GM5HG0A 适配筛选）

基于未加壳的 `SystrayComponent.exe`、`Strings_Json/zh-cn.json`、`appsettings*.json`、`GamingCenter3_Cross.dll` 字符串探针与本机 `ItemSupport` 注册表交叉核对：

#### 4A. 官方托盘菜单结构（来自未加壳 `SystrayComponent.exe` + `zh-cn.json`）
- 通信机制：通过本地 MQTT（`M2Mqtt.Net.dll`）订阅 `Fan/Status`、`Tray/Status`、`Customize/SupportControl`、`Customize/SupportInfo`，发布 `Fan/Control`、`OpenApp`、`Exit`。
- 菜单项：
  - `打开电竞中心 / 打开控制中心`（`strTrayLaunch` / `strTrayLaunchControlCenter`）
  - `模式选择 / 功耗管理` 子菜单：办公 (`OPERATING_OFFICE_MODE`) / 游戏·均衡 (`OPERATING_GAMING_MODE`) / 狂暴 (`OPERATING_TURBO_MODE`) / 自定义 (`OPERATING_CUSTOM_MODE`)（按 `TurboModeSupport` 动态显隐，并支持 `20db` / `静音` 商用变体）
  - `退出`（`strTrayExit`）
- **对比我们当前 `app-ui` 托盘**：我们的托盘已原生内置 **显示主窗口 + 三档模式子菜单 + 一键强冷复选 + 重新锁定只读 + 退出程序 + 动态温转 Tooltip**，且零 MQTT 依赖、零后台 UWP 桥接进程，设计更简洁安全。

#### 4B. 官方 `.48` 实用功能盘点与 GM5HG0A 支持筛选

| 功能模块 | 本机 `ItemSupport` | 官方来源 / 键名 | 协议状态与后续迭代建议 |
| :--- | :--- | :--- | :--- |
| **电池循环次数读取**（`0x04A6/0x04A7`） | 支持 | `ECSpec.ADDR_EC_BT1CycleCount_BYTE1/2` | **高优先级 / 零风险只读**：本机实读 `14` 次，直接加进 `overview` / `battery_keyboard` 即可 |
| **电池健康精细阈值**（`0x07B9`/`0x07D0`） | 需实测 | `BatteryProtection2.Set/ReadBatteryChargingLimit_Up/Down` | **中优先级 / 待单步核实**：本机目前 `0x00/0x00`（未激活），可先做只读回显，暂不开写入 |
| **电池真实温度换算**（`0x04A2/0x04A3`） | 支持 | `ecBt1Temperature`（16-bit LE 0.1K） | **最高优先级 / 立即可修**：从单字节错显 `214 °C` 修复为 `28.9 °C` |
| **AMD CPU 温度 `Thermal Zone` 主源** | 支持 | `\_sb.ectz` / `\_tz.tz01`（与 `0x043E` 仅差 `0.2°C`） | **高优先级 / 零风险只读**：优先读 Windows Thermal Zone 或标明双源对照，提升可信度 |
| **自动刷新率 / 模式刷新率** | 支持（纯 Win32 API） | `strAutoRefreshRate`（DC 切低刷新率）、`strModeRefreshRate`（随模式切刷新率） | **高优先级 / 零 EC 风险**：纯 Windows `ChangeDisplaySettingsExW` 实现，非常适合翼龙 15 Pro 240Hz 续航切换（不碰 EC！） |
| **独显直连 / 混合模式状态** | `DGpuDirectConnectionSupport = 1` | `strDGpuDirectConnection` / `strDgpuOnlyStatusOn/Off`（重启生效） | **中优先级**：可先做**只读状态显示**（NVML D3Cold 睡眠/唤醒指示已有），切换需逆向 BIOS/UEFI 变量，暂不盲写 |
| **屏幕色彩管理 / ICC 校色配置文件** | `ColorCalibrationSupport = 1` | `ColorProfileControl` / `strColorManagement` | **低优先级**：可先展示当前关联 ICC 名称 |
| **Fn / Win 键锁定 & 触摸板开关** | `NumPadSupport = 1` | `strWinKey` / `strFnKey` / `strwdTouchpadSwitch` + 现有热键事件 `0x40/0x41/0xB8` | **低优先级**：热键通知已接入，后续可做状态胶囊 |
| **来电自动开机 / USB 关机充电** | `AcRecoverySwitchSupport = 1` | `strAcRecovery` / `strUSBCharge`（二选一） | **低优先级**：涉及额外 EC 位定义且 `.48` 加壳，暂不纳入 |
| **海岸灯带 / 水冷 / Type-C 优先** | 全部 `= 0` | `LightbarSupport/LiquidCoolingSupport/TypeCSupport` | **不适用本机 GM5HG0A**，无需实现 |
| **OSD 弹窗 / 游戏内监控浮窗** | 适用 | `OSDManager` / `strGDTitle` | 可选远期功能；当前托盘 Tooltip + 轻量桌面窗口已足够克制 |

---

## 3. 给第 2 步精修的具体改动建议（精确到文件与行号）

> 本轮**未修改**以下任何代码文件，待你确认后即可立即执行第 2 步精修。

1. **修复电池温度 `0x04A2/0x04A3` 16 位小端 0.1K 换算**（消除 `214 °C` 误显）：
   - [registers.rs](file:///d:/ai-work/mechrevo-control/crates/hw-core/src/registers.rs#L38)：保留 `ADDR_BATTERY_TEMP = 0x04A2`，新增 `ADDR_BATTERY_TEMP_HI = 0x04A3`、`ADDR_BATTERY_CYCLE_LO = 0x04A6`、`ADDR_BATTERY_CYCLE_HI = 0x04A7`（并顺手新增 `combine_le_u16` 与 `decode_sbs_temp_c(low, high) -> Option<f32>`，合理范围 `-20.0..=100.0` 防异常值）。
   - [telemetry.rs](file:///d:/ai-work/mechrevo-control/crates/hw-core/src/telemetry.rs#L37)：`TELEMETRY_ADDRS` 增加 `0x04A3`、`0x04A6`、`0x04A7`；将 `battery_ec_temp_c: u8` 升级为 `Option<f64>`（`28.9 °C`）并新增 `battery_cycle_count: Option<u16>`（`14 次`）。
   - [ec_bus.rs](file:///d:/ai-work/mechrevo-control/crates/hw-core/src/ec_bus.rs#L419)：更新 `MockEcBus` 初始镜像，`0x04A2/0x04A3 = 0xCC/0x0B`（`28.9°C`）、`0x04A6/0x04A7 = 0x0E/0x00`（`14 次`）。
   - [overview.rs](file:///d:/ai-work/mechrevo-control/crates/app-ui/src/views/overview.rs#L191)：格式化显示 `28.9 °C`（异常则显示 `--`）与可选循环次数；[state.rs](file:///d:/ai-work/mechrevo-control/crates/app-ui/src/state.rs#L588) 同步更新测试夹具。
2. **优化非 Custom 模式下的 PL 功耗墙展示**（消除误解性的 `PL1 0W · PL2 0W · PL4 0W`）：
   - 在 [overview.rs](file:///d:/ai-work/mechrevo-control/crates/app-ui/src/views/overview.rs) 的底部快捷控制条中：当 `mode != Some(PerfMode::Custom)` 且 `pl1 == 0 && pl2 == 0 && pl4 == 0` 时，显示 `EC 内置预设（参考 Office 35/35/70 · Gaming 65/65/100 · Turbo 90/90/100W）` 或对应模式的默认表值。
3. **总览页一屏紧凑布局微调**：
   - 在 `kpi_card.rs` 与 `overview.rs` 略微收紧 `padding`（`18px → 15px`）、`gap`（`16px → 12px`）、`sparkline` 高度（`46px → 38px`），确保 `1180×760` 默认窗口下 2×2 KPI 卡 + 顶部横幅 + 底部「快捷性能切换」条 **零滚动一屏完整显示**。
4. **补充协议矩阵与单测**：
   - 在 `diagnostics.rs` 协议矩阵中补充 `0x04A2/0x04A3`（16 位小端 0.1K 实机核实）、`0x04A6/0x04A7`（循环次数）、以及 `0x078C` 最新观测（`0x60` Bit1=0/Bit4=0，仍 `UNVERIFIED` 锁定）。
   - 在 `hw-core` 新增 `decode_sbs_temp_c(0xCC, 0x0B) ≈ 28.85` 与 `decode_sbs_temp_c(0xD6, 0x0B) ≈ 29.85` 回归单测。
5. **保持不变的安全红线**：
   - 继续拦截 `0x078C / 0x0767 / 0x0769..0x076B / 0x07AB / 0x043E / 0x044F` 写入；
   - 继续默认硬只读启动（需 `--allow-write` + `UNLOCK_EC_WRITE` + 无 OEM 冲突）；
   - 继续保留 `0x07A6` / `0x07C6` 读改写（本次实机 `0x07A6=0x09` 再次证实低位存在其他标志位）。
6. **可选瘦身（发布阶段）**：将 `gpui_kit_assets::AllAssets` 替换为仅含约 20 个所用图标的 `icon_assets!` 宏，显著降低可执行文件体积与常驻内存。
