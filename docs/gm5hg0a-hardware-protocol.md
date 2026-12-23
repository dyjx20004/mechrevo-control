# MECHREVO Yilong15Pro (GM5HG0A) 硬件控制协议备忘录

> 来源：本机只读分析 `GCUService.exe` (v5.17.51.27，SHA-256 `0630ae53a5a2fb616d7b51b38e34a3520dedb2024c759fd82628c472d3813cf5`)、
> `HKLM\SOFTWARE\OEM\GamingCenter2\ItemSupport`、`UserFanTables\DefaultFanTable_{Office,Gaming,Turbo}.json`
> 与 `\\.\ACPIDriver` 实机只读验证。
>
> A0 二进制分析方式：使用 ILSpy 11.3.0 对 .NET Framework 4.8 托管程序集进行**纯静态反编译**，未运行原厂服务、未调用其写入逻辑、未向 EC 写入任何字节。下文方法名与行号对应上述 SHA-256 的该版本；任何不同版本二进制均需重新核实。

## 1. 本机硬件画像

- **机型 / 主板**：`MECHREVO Yilong15Pro Series GM5HG0A`（同方 Uniwill 模具）
- **BIOS / EC**：`N.1.09MRO19` / EC `1.15` / `BIOS_PROJECT_ID = IDA` / `ProjectID = 25 (0x19)`
- **平台**：AMD Ryzen 7 8845H（Radeon 780M，2560×1600@240Hz）+ NVIDIA GeForce RTX 4060 Laptop 8GB
- **本机硬件特性开关**：
  - `RamFan1p5Support = 1`（走 `MyFanManager_RamFan1p5` + `FanTable_Manager1p5`）
  - `TurboModeSupport = 1`, `FanSettingsSupport = 1`, `OcSettingsSupport = 1`
  - `DGpuDirectConnectionSupport = 1`, `ColorCalibrationSupport = 1`
  - `KeyboardSupport = 1`, `KeyboardType = 1`（单区 EC RGB 键盘，走 `SingleZone`）
  - `LightbarSupport = 0`, `RGBLightbarSupport = 0`, `LiquidCoolingSupport = 0`

---

## 2. 底层 EC 访问双通道

### 通道 A（首选）：直连本机驱动 `\\.\ACPIDriver` (`UWACPIDriver.sys`)

> 实机验证：**普通用户权限下即可直接 `CreateFileW` 打开并读写，无需 UAC 提权**，延迟极低且不依赖 COM/WMI。

- **打开设备**：`CreateFileW(r"\\.\ACPIDriver", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL)`
- **读 EC 单字节** (`IOCTL_GPD_ACPI_ECREAD = 0x9C40_A488`)：
  - 输入：`[addr as i32]`（4 字节）
  - 输出：`out: i32`（4 字节），有效值为 `(out & 0xFF) as u8`
- **写 EC 单字节** (`IOCTL_GPD_ACPI_ECWRITE = 0x9C40_A48C`)：
  - 输入：`[addr as i32, value as i32]`（8 字节）
  - 输出：`out: i32`（4 字节）
- **串行保护**：原厂 `AcpiCtrl.Read/Write` 使用进程级 `m_lock_ec` 并在每次访问后 `Thread.Sleep(10)`；反编译源码 `AcpiCtrl.cs` 的 `DelayTime = 10`。阶段 A 后端同样对所有 EC 访问使用全局互斥锁，并保证任意两次访问间隔 `>= 10 ms`。
- **阶段 A 中的硬只读保护**：驱动即使只做 EC 读 IOCTL 也要求句柄以 `GENERIC_READ | GENERIC_WRITE` 打开（本次实测仅 `GENERIC_READ` 时 `DeviceIoControl` 返回 `WinError=5`）。因此真实 `AcpiEcBus` 按驱动要求申请 RW 句柄，但 `allow_write=False` 时 `write_byte` 在调用任何 `DeviceIoControl` 之前直接抛出 `EcWriteDisabledError`；即使 `allow_write=True` 也要求地址命中已验证写入白名单。只读保护是软件层硬拦截，不是依赖句柄权限。

### 通道 B（后备与热键事件）：WMI `root\WMI`

- **对象**：`AcpiTest_MULong.InstanceName='ACPI\PNP0C14\1_1'`，方法 `GetSetULong(Data: u64) -> Return: u32`
  - 读 EC：`Data = 0x0000_0100_0000_0000u64 + (addr as u64)`
  - 写 EC：`Data = ((val as u64) << 16) + (addr as u64)`
- **热键事件订阅**：WMI Event `AcpiTest_EventULong`，读取 `ULong` 字段（ScanCode）：
  - `0xB0`: 模式切换热键 (`OSD_FanModeSwitch`)
  - `0xA7`: 强冷状态更新 (`OSD_FANBOOST_UPDATE`)
  - `0x3B..=0x3F`: 键盘背光亮度 0~4 (`OSD_KB_LED_LEVEL0..4`)
  - `0x40` / `0x41`: Win 键锁 / 解锁 (`OSD_WINKEY_LOCK` / `UNLOCK`)
  - `0xB8`: Fn 锁切换 (`OSD_FnChange`)

---

## 3. MVP 功能核心 EC 寄存器映射

### 3.1 基础识别与风扇实时转速（已实机读取验证）

| 功能 | EC 地址 | 解析规则 | 本机实测值 |
| :--- | :--- | :--- | :--- |
| Project ID | `0x0740` | `u8` | `0x19` (`25`) |
| CPU 主风扇 RPM | `0x0464` (高) / `0x0465` (低) | `((b_h as u16) << 8) \| (b_l as u16)` | `0x08FA` (`2298 RPM`) |
| GPU 副风扇 RPM | `0x046C` (高) / `0x046B` (低) | `((b_h as u16) << 8) \| (b_l as u16)`，**高、低字节地址非连续降序** | `0x0941` (`2369 RPM`) |
| 电池电量 RSOC / 温度 | `0x04AB` / `0x04A2` | `u8`（RSOC 0..100%，温度候选值） | 配合 Windows Battery API |

> 原厂常量亦证实副风扇字节顺序：`ADDR_EC_SECOND_FAN_RPM_BYTE1 = 1132 (0x046C)`、`ADDR_EC_SECOND_FAN_RPM_BYTE2 = 1131 (0x046B)`（`ECSpec`）。
> 切勿按相邻地址 `0x046B`(高)/`0x046C`(低) 拼接。

### 3.2 温度遥测（CPU / GPU）——`UNVERIFIED`

**A0 核实结论：`0x043E` 与 `0x044F` 未能在 `GCUService.exe` 中实证为 CPU/GPU 温度 EC 寄存器，标记 `UNVERIFIED`。**

- 对反编译源码全文检索 `1086 (0x043E)`、`1103 (0x044F)`、`0x43E`、`0x44F` 均为 0 命中；`MyEcCtrl` 无这两个地址的读取方法。
- 原厂 `CPUInfo.GetCPUTemperature()`（反编译行约 50408）读取 Windows 性能计数器 `Thermal Zone Information\Temperature`，取两次 `NextValue()` 后减 `273.2`；`GCUService` 的 `GetCpuTemperature()` 直接调用它，并不走 EC。
- 原厂 GPU 温度 `GetGpuTemperature()` 来自 `GetNVTemperature`（NVAPI）或 AMD ADL 路径，而非 `0x044F`。
- 因此 `0x043E=59`、`0x044F=52` 目前只能作为**只读候选采样值**：阶段 A 遥测会读取并展示，但会同时输出 `temperature_verified=false` 与 `UNVERIFIED` 说明，不能据此推断其确切传感器归属或换算规则；更不会向温度寄存器写入。
- **保持拦截**：写入白名单不包含 `0x043E`、`0x044F` 及任何温度寄存器；原厂代码中没有写温度传感器的路径。
- **待人工验证**：保持只读，在空载/单烤 CPU/单烤 GPU/双烤状态下同时采集 `0x043E`、`0x044F` 与 Windows Thermal Zone、NVML 温度变化，确认归属和编码后才可升级为 verified。

### 3.3 性能模式与一键强冷（A0 已核实实际 RamFan1p5 路径）

| 寄存器 | 地址 | 位定义 / 含义 |
| :--- | :--- | :--- |
| `ADDR_MAFAN_CONTROL_BYTE` | `0x0751` | 原厂 `MyFanManager_RamFan1p5.SetFanMode(mode)` 整字节写：`Office (mode=0) = 0xA0`（Bit7+Bit5），`Gaming (mode=1) = 0x00`，`Turbo (mode=2) = 0x10 (Bit4)`，`Custom (mode=3) = 0x00`（`OverClockingEnabled=1` 时为 `0x10`）；任意模式下若强冷开启则再 `OR 0x40 (Bit6)`。`0xE0/0x40/0x50` 分别为 Office/Gaming/Turbo 开启强冷后的字节。 |
| `ADDR_BIOS_OEM_BYTE2` 邻近自定义标志 | `0x0726`（十进制 1830） | `SetFanMode(mode)` 在写完 `0x0751` 后读改写 `0x0726`：`mode==3 (Custom)` 置 `Bit7=1`，否则清 `Bit7=0`；其余位保留。 |
| 强冷 | `0x0751` Bit6 | `SetFanBoost(status)`：`status==1` 时 `b \|= 0x40`，否则 `b &= 0xBF`，保留其余位。`MyFanManager_RamFan1p5.SetFanMode` 则按模式重建基础字节并合并 Bit6。 |
| `ADDR_MyFanCCI_Mode_Index` | `0x07AB` | **UNVERIFIED / 不用于本机实际路径**：`RamFan1p5` 管理器全文未写入 `0x07AB`；只有旧版 `MyFanManager_Intel/QC` 的 `SetModeProfileIndex` 写入 `0x07AB`（值 1/2/3），不是文档早期猜测的 Office=0/Gaming=1/Turbo=2/Custom=3。阶段 A 禁止写 `0x07AB`。 |
| `ADDR_PL1/PL2/PL4_SETTING_VALUE` | `0x0783` / `0x0784` / `0x0785` | 1 字节无符号整数，单位 1 W。**仅 Custom(mode=3) 的原厂路径按 PL1→PL2→PL4 顺序直接写入**；非 Custom 在原厂 AMD 分支写 `0x00/0x00/0x00` 作为让 EC 使用内置预设的哨兵。 |
| 默认功耗墙只读参考 | Gaming `0x0730..0x0733`, Office `0x0734..0x0737`, Turbo `0x07A7..0x07AA` | 每表 4 字节 `PL1, PL2, PL4, DState`；原厂 `GetGamingPLDefaultValue/GetOfficePLDefaultValue/GetTurboPLDefaultValue` 读取。本机只读表对应 1 W 单位参考值：Office `35/35/70 W`、Gaming `65/65/100 W`、Turbo `90/90/100 W`。注：`0x07A7..AA` 在旧代码常量中也曾命名为 BatterySaver 默认值，名称存在版本复用；实测按 Turbo 默认表读取。 |

**A0 核实到的原厂写入顺序（`MyFanManager_RamFan1p5.SetUserProfile(mode)`，反编译行约 76379–76540）：**

1. `SetFanMode(mode)`：写 `0x0751` 模式/强冷组合字节 → 读改写 `0x0726` Bit7 自定义标志。
2. `FanTable.SetFanTable(...)`：若 `FanSafetyProtect==1` 强制对应模式默认表；否则应用当前配置的 16 档风扇表（默认刷新或直接写表，见 3.4）。
3. 功耗墙：AMD 平台在 `mode==3 (Custom)` 时依次 `SetPL1Value → SetPL2Value → SetPL4Value`，即 `0x0783 → 0x0784 → 0x0785`；非 Custom 分支写 `0,0,0` 哨兵（不是 0 W 限制，而是交还 EC 预设）。
4. 之后才处理 GPU 动态加速、TCC、风扇切换速度等无关功能；阶段 A 不实现、不写这些寄存器。

**阶段 A 原型取舍（显式声明）：**

- 按上述顺序写 `0x0751 → 0x0726 → （可选）0x0783 → 0x0784 → 0x0785`，并逐项回读。
- `custom` 必须显式提供 `pl1/pl2/pl4`；非 Custom 若未提供 PL 参数则不写 `0x0783..85`（不复制原厂 `0/0/0` 哨兵，因为阶段 A 安全护栏禁止 <15 W 的写入）；若显式提供 PL，原型允许在模式切换后覆盖写入并经安全护栏校验。此“预设模式显式 PL 覆盖”属于原型扩展，真机单步验证前保持 `--allow-write` 关闭。
- `0x07AB` 不写入，状态显示不依赖它；状态中的 `custom` 依据 `0x0726` Bit7 判定。

### 3.4 自定义风扇曲线 (`RamFan1p5`, 16 档)

| 寄存器段 | 地址范围 | 说明 |
| :--- | :--- | :--- |
| CPU 升温点 (`TempUp`) | `0x0F00 ..= 0x0F0F` | 16 个温度阈值 (°C)；写表时 `EC_UP[i] = JSON.CPU[i+1].UpT`（`i=0..14`），`EC_UP[15]=0xFF` |
| CPU 降温点 (`TempDown`) | `0x0F10 ..= 0x0F1F` | 写表时 `EC_DOWN[i+1] = JSON.CPU[i].DownT`（`i=0..14`）；`EC_DOWN[0]` 不写，保持原值/默认表值 |
| CPU 占空比 (`Duty`) | `0x0F20 ..= 0x0F2F` | **写入值 =`percent * 2`（0..200）**；回读时 `Duty = raw / 2` 整除 |
| GPU 升温点 (`TempUp`) | `0x0F30 ..= 0x0F3F` | 与 CPU 相同：`EC_UP[i] = JSON.GPU[i+1].UpT`，顶槽写 `0xFF` |
| GPU 降温点 (`TempDown`) | `0x0F40 ..= 0x0F4F` | `EC_DOWN[i+1] = JSON.GPU[i].DownT`，`EC_DOWN[0]` 不写 |
| GPU 占空比 (`Duty`) | `0x0F50 ..= 0x0F5F` | **写入值 =`percent * 2`（0..200）**；`0x0F5D..0x0F5F` 与状态/控制寄存器地址重叠 |
| 曲线状态与控制 | `0x0F5D` (`STATUS1`), `0x0F5E` (`STATUS2`), `0x0F5F` (`CTRL`) | 刷新默认表：先 `0x0F5F = mode`，再 `0x0F5D = 0xFD`，再 `0x0F5E = 0xC9`；`mode` 编码为 `Turbo=1`, `Gaming=2`, `Office=3`（`FanTable1p5Type`，**不同于 `0x0751` 的模式顺序**） |
| 自定义曲线总开关 | `0x07C6` (`ADDR_AP_OEM_BYTE6`) | **Bit2，掩码 `0x04`**，已核实，详见 3.5 |

**地址复用说明（已从 `FanTable_Manager1p5` 证实）**：

- `0x0F5D..0x0F5F` 同时落在 GPU 占空比槽位 13/14/15 的地址区间内；原厂 `SetEcFanTable` 的 `j=0..15` 循环确实写 `0x0F5F = GPU[15].Duty*2`。
- 合法占空比原始值仅 `0..200 (0xC8)`，不可能等于 `0xFD (253)`、`0xC9 (201)`，也不会取 `CTRL mode=1..3`；因此魔法序列可区分于普通表写入。原厂刷新完成后读 `0x0F5D/0x0F5E/0x0F5F` 又会作为 GPU 占空比原始值被读取。
- 阶段 A 写表期间先清 `0x07C6` Bit2、写完 94 个表字节后再按原厂 `SetFanControlByRamFan1p5(true)` 规则恢复；刷新默认表时不要求三个魔法写回读等于写入值（硬件状态机消费魔法），改为轮询 `status1 != 0xFD && status2 != 0xC9`，最多 10 次 × 500 ms，成功后回读整表。

**原厂 JSON 字段结构与 A0 核实到的映射（`FanTable_Manager1p5.GetEcFanTable/SetEcFanTable`，反编译行约 79725–79823）：**

- `DefaultFanTable_Office.json`：CPU 有效 `UpT` 9 档（ID0..8，`Duty 0→55`，最高 55%），GPU 有效 9 档，`Cpu/GpuTemp_DefaultMaxLevel=9`。
- `DefaultFanTable_Gaming.json`：CPU 有效 10 档（ID0..9，`Duty 0→95`，最高 95%），GPU 有效 10 档（最高 95%），默认最大等级 10。
- `DefaultFanTable_Turbo.json`：CPU 有效 11 档（ID0..10，`Duty 0→100`，最高 100%），GPU 有效 11 档（最高 100%），默认最大等级 11。
- 三表均 `Activated=false`, `FanControlRespective=false`，每侧严格 16 项 `{ID, UpT, DownT, Duty}`；尾部未用槽位 `UpT=DownT=255`，且尾部 `Duty` 延续最高档值。
- **JSON 与 EC 排布存在固定错位**：EC 读表时 `fantable.CPU[0].UpT=0`，`CPU[i].UpT` 取 `EC[0x0F00+i-1]`（i>=1）；`CPU[i].DownT` 取 `EC[0x0F10+i+1]`（i<15），`CPU[15].DownT` 取 `EC[0x0F1F]`；GPU 同理。写表严格按同样的移位规则，因此阶段 A 不把 JSON 的 16 行直接平铺到连续地址。
- **迟滞语义状态**：从官方 JSON 可实证的静态结构是：`UpT[0]=0`；有效档 `UpT` 非递减（GPU 首两个过渡档可同为 53）；`DownT` 整体非递减；最高有效档 `DownT=255`；未用尾部 `UpT=DownT=255`；`Duty` 全 16 档非递减。对 `Duty>0` 的有效档，官方表均满足 `DownT >= UpT`（例如 Office CPU 47/52、Gaming GPU 53/57）；但 EC 固件内部比较方向无动态观测，`DownT/UpT` 的物理迟滞方向**未 100% 实证**。阶段 A 仅采用上述保守静态结构校验，并额外执行 `>=85°C` 与最高温档 `Duty>=75%` 保底红线；不宣称已实证固件比较器语义。
- **重启/默认刷新顺序全量版**（`RefreshDefaultFanTableAll`）：先 `Set_APExistToEC(false)` 清 `0x0741` Bit0 → 依次刷新 Gaming(2)、Office(3)、Turbo(1) → 读取三表并保存 → `Set_APExistToEC(true)`。阶段 A 的单模式 `reset_fan_curve_default` 只执行单次魔法序列，不触碰 `0x0741`。

### 3.5 `0x07C6` (`ADDR_AP_OEM_BYTE6`) —— RamFan1p5 开关

**A0 结论（已核实）：确切位掩码为 `Bit2 = 0x04`。**

- 证据：`MyFanTableCtrl.SetFanControlByRamFan1p5(bool status)`（反编译行约 81080–81101）：
  - `byte b = 251 (0xFB)`，读 `1990 (0x07C6)`，先清 Bit2；若 `status==true` 且读取 `0x0F00` 或 `0x0F01` 任一非 0，则 `b2=4`，写入 `(Data & 0xFB) | 0x04`；否则写 `(Data & 0xFB)`。
  - `DisableByService()/Uninstall()` 调 `SetFanControlByRamFan1p5(false)`；`SetFanTable()` 队列任务按 `false → 写表 → true` 包裹表更新。
- 同寄存器低两位另用于 Gpu Whisper Mode（`SetWhisperModeStatusDisable` 清 `0x03`、`GetWisperModeStatus` 读 `Data & 0x03`），因此必须**读改写**，绝不能整字节写 `0x04`/`0x00` 覆盖 Whisper 位。
- 阶段 A 写自定义曲线后，`enable=true` 时严格按原厂判据：`(EC[0x0F00] != 0 || EC[0x0F01] != 0)` 才置 Bit2；`enable=false` 保持 Bit2=0。

### 3.6 电池健康充电保护（已核实）

| 寄存器 | 地址 | 位定义 / 含义 |
| :--- | :--- | :--- |
| `ADDR_AP_OEM_BYTE4` | `0x07A6`（十进制 1958） | 原厂 `BatteryProtection2.SetHealthProtectionHigh/Middle/Low` 实测位操作：High/充满：Bit4=0, Bit5=0；Middle/均衡：Bit4=1, Bit5=0；Low/养护：Bit4=0, Bit5=1。其余位保留（同寄存器 Bit1 还被 `SetOverBoostByDynamicTemp` 使用）。 |
| 充电上限 / 下限 | `0x07B9` / `0x07D0` | 精细阈值寄存器（按机型支持情况启用，阶段 A 不写） |

### 3.7 单区键盘背光 (`SingleZone`, `KeyboardType = 1`)

#### A0 核实到的 `0x078C` (`ADDR_SINGLEKBL_ENABLE`, 十进制 1932) 静态编码

证据：`SingleZone.SetPowerDisable_EC`（行约 64924–64932）、`SingleZone.SetBrightness_EC`（行约 64934–64975）、`SingleZone.ConvertToLevel`（行约 65025–65044）、`SingleZone.SetRGBLevel`（行约 65385–65396）。

| 位 | 含义 |
| :--- | :--- |
| Bit1 (`0x02`) | 供电关闭/熄灭标志：`1 = Off`，`0 = On`。原厂 `SetPowerStatus(Off)` 调 `SetPowerDisable_EC(enable:true)` 置 1；`On` 调 `enable:false` 清 0（参数名是“disable enable”，容易误读，以上下文调用为准）。 |
| Bits7:5 (`0xE0`) | 亮度等级 `0..4` 的 3-bit 二进制：`000=0`, `001=1`, `010=2`, `011=3`, `100=4`；原厂 `ConvertToLevel` 只读取 `bit7`、`bit6/bit5` 组合。 |
| Bit4 (`0x10`) | 原厂 `SetBrightness_EC` 写入时**强制置 1**：先 `Data \|=0x10; Data &=0x1F; Data \|= (level << 5)`，保留低 5 位。`ConvertToLevel` 忽略 Bit4。 |
| Bits3:2 (`0x0C`) | 与 `SetTurboMode(type)` 共用的 Turbo 模式类型编码（`type=1..4` 对应 `0,4,8,12`）；写 `0x078C` 必须读改写保留。 |
| Bit0 | 保留原值。 |

按原厂 setter 计算、保留低 5 位时的高 5 位输出：
`level 0 → 0x10`，`level 1 → 0x30`，`level 2 → 0x50`，`level 3 → 0x70`，`level 4 → 0x90`（再按开关状态处理 Bit1）。

RGB 通道：`0x0769`(R) / `0x076A`(G) / `0x076B`(B)，每通道等级范围 `0..50`；原厂 `RGBValueToLevel(value, Base=5)` 对 0..255 颜色按 `clamp(value/5, 1, 50)`（G/B 默认除数 6 并对预设色表做特殊值覆盖）；写完后对 `0x0767` (`ADDR_TRIGGER_BYTE`) 读改写，置 **Bit5 (`0x20`, RGBKeybaord_Trigger)** 触发。默认色寄存器 `0x076C..0x076E` 为只读参考（阶段 A 不写）。

#### 实机单步验证结果（2026-12-23，详见 `docs/kb-078c-verify.md`）

- 此前只读快照读到 `0x078C = 0x62`（`0b0110_0010`，`Bit4=0`、`Bits7:5=3`、`Bit1=1`），曾与原厂 setter 强制置 `Bit4=1` 的静态逻辑存在表面差异。
- **2026-12-23 实机单步盯屏验证已完成，结论改为「分项分级放开」**：
  - **背光开关（`0x078C` Bit1，`1=Off / 0=On`）**：**`VERIFIED`**。纯读改写 `0x60 -> 0x62`（不置 Bit4）键盘立即熄灭，保持 4 秒后恢复 `0x60` 复亮，完全可逆。
  - **亮度档位（`0x078C` Bits7:5 + Bit4）**：**协议层已破案、`PARTIALLY VERIFIED` / 实验性放开**。按 `(cur & 0x1F) | 0x10 | (level << 5)` 写入 `0x30/0x90/0x70` 后，回读自动变为 `0x20/0x80/0x60`——证实 **`Bit4` 是 EC 消费即自动清零的提交位**，`Bits7:5` 保持目标档位（因此校验回读必须忽略 `Bit4`）。肉眼亮度差异未获明确正向感知，先在 UI 开放 0–4 档供暗光环境手动复核。
  - **单区 RGB 调色（`0x0769..0x076B` + `0x0767` Bit5）**：**继续维持 `UNVERIFIED` 永久拦截写入**。实测写入 `(50, 1, 1)` 并置 `0x0767 Bit5` 后，`Bit5` 同样自动清零、RGB 回读 `(50, 1, 1)`，但键盘灯色**完全未变化**（且初始 RGB=(0,0,0) 时键盘仍亮着），需后续排查新版 `GCUService.exe` 的 RGB 下发路径与 `0x076C..0x076E` 等寄存器。
- **白名单策略**：仅将 `0x078C` 移入可写白名单（严格读改写保留 `Bits3:2` 与 `Bit0`，仅改开关时纯改 `Bit1`，改亮度时置 `Bit4=1` 且回读校验忽略 `Bit4`）；`0x0767`、`0x0769..0x076B` 仍由 `SafetyGuard` 永久拦截返回 `403 UNVERIFIED_PROTOCOL`。`controller.set_keyboard_backlight`（含 RGB）预检 `ADDR_RGB_R` 以保证原子拦截，不半途写入 `0x078C`。

---

## 4. A0 四项核实汇总

| 项目 | 结论 | 状态 |
| :--- | :--- | :--- |
| (a) CPU/GPU 温度 EC 寄存器 | `GCUService` 不读 `0x043E/0x044F`；CPU 用 Windows `Thermal Zone Information` 性能计数器减 273.2，GPU 用 NVAPI/ADL。仅将两地址作为只读候选遥测，`temperature_verified=false` | **UNVERIFIED（只读观测；禁止写入）** |
| (b) `0x07C6` RamFan1p5 开关 | **Bit2，掩码 `0x04`**；写前清 `&0xFB`，按 `EC[0x0F00]\|\|EC[0x0F01]` 非零置位；保留 Whisper 低两位 | **VERIFIED（静态源码 100%）** |
| (c) `0x078C` 单区键盘背光 | `Bit1` 开关实测通过（纯改 `Bit1` 即生效）；`Bit4` 为 EC 自动清零提交位，`Bits7:5` 亮度档位实验性开放 0–4 档供暗光复核；RGB `0x0769..B`+`0x0767 Bit5` 实测未变色继续拦截 | **`0x078C` VERIFIED（分项放开）；RGB 仍 UNVERIFIED** |
| (d) 模式/功耗墙顺序 | 实际 RamFan1p5 路径：`0x0751`（Office A0/Gaming 00/Turbo 10/Custom 00+OC位，强冷 OR40）→`0x0726` Bit7 自定义标志→Custom 顺序 `0x0783→0x0784→0x0785`；非 Custom 原厂写 0 哨兵。`0x07AB` 不属于本机实际路径 | **VERIFIED（写入顺序/位值）；`0x07AB` 写入保持拦截；迟滞物理比较方向为静态推断** |

## 5. 安全边界与互斥规则

1. **禁止触碰 BIOS 刷写与未验证寄存器**：不实现 `BIOS_OTA`；不写 `0x07AB`、`0x0767`、`0x0769..0x076B`、`0x043E`、`0x044F`、默认表寄存器、`0x0740/0x0741/0x0726` 以外的未知地址（`0x0726` 仅由原厂验证的模式流程写 Bit7 读改写；`0x078C` 仅限读改写开关 `Bit1` 与亮度 `Bits7:5`/`Bit4` 保留低位）。
2. **写前四重门禁**：白名单 + ProjectID==0x19 + read_only==False + 无原厂冲突进程。只读锁最先拦截，确保绝不在只读状态进入写入路径。`GET /api/health` 同时暴露 `write_capable`；当真实总线处于硬只读（`write_capable=False`）时，解锁请求返回 `403 BUS_READ_ONLY` 并保持 `read_only=True`，必须先以 `--allow-write` 重启服务才可解锁。
3. **风扇曲线安全护栏**：16 档、尾部 255、非递减 UpT/Duty、保守迟滞结构校验，`>=85°C` 及最高有效温档强制 `Duty>=75%`，占空比写 `duty*2` 并逐字节回读。
4. **防止与原厂服务抢写 EC**：写入前检测 `GCUService.exe` / `GamingCenter3_Cross.exe` / `GCUBridge.exe`；阶段 A 真机测试保持只读，实际写入需先暂停原厂控制进程并人工确认。
5. **实机零写入红线**：自动化测试仅用 `MockEcBus`；真实 `AcpiEcBus` 因驱动要求申请 RW 句柄，但写方法在 `allow_write=False` 时于 ioctl 之前抛错；`smoke_readonly.py` 仅发 GET 与预期被拒绝的 POST，保持零 EC 写入。
