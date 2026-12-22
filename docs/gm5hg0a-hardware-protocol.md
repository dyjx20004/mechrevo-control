# MECHREVO Yilong15Pro (GM5HG0A) 硬件控制协议备忘录

> 来源：本机只读分析 `GCUService.exe` (v5.17.51.27)、`HKLM\SOFTWARE\OEM\GamingCenter2\ItemSupport` 与 `\\.\ACPIDriver` 实机只读验证。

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
- **串行保护**：所有 EC 读写操作需加全局互斥锁（原厂每次读写间隔 `10ms` 左右）。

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
| GPU 副风扇 RPM | `0x046C` (高) / `0x046B` (低) | `((b_h as u16) << 8) \| (b_l as u16)` | `0x0941` (`2369 RPM`) |
| 电池电量 RSOC / 温度 | `0x04AB` / `0x04A2` | `u8` | 配合 Windows Battery API |

### 3.2 性能模式与一键强冷

| 寄存器 | 地址 | 位定义 / 含义 |
| :--- | :--- | :--- |
| `ADDR_MAFAN_CONTROL_BYTE` | `0x0751` | `Normal=0x00`, `Turbo=0x10 (Bit4)`, `FanBoost=0x40 (Bit6)`, `UserFan=0x80 (Bit7)` |
| `ADDR_MyFanCCI_Mode_Index` | `0x07AB` | 运行模式索引 (`Office=0`, `Gaming=1`, `Turbo=2`, `Custom=3`) |
| `ADDR_PL1/PL2/PL4_SETTING_VALUE` | `0x0783` / `0x0784` / `0x0785` | CPU 功耗墙设置值 |
| 默认功耗墙只读参考 | Gaming `0x0730..0x0733`, Office `0x0734..0x0737`, Turbo `0x07A7..0x07AA` | `PL1`, `PL2`, `PL4`, `DState` |

### 3.3 自定义风扇曲线 (`RamFan1p5`, 16 档)

| 寄存器段 | 地址范围 | 说明 |
| :--- | :--- | :--- |
| CPU 升温点 (`TempUp`) | `0x0F00 ..= 0x0F0F` | 16 个温度阈值 (°C) |
| CPU 降温点 (`TempDown`) | `0x0F10 ..= 0x0F1F` | 16 个迟滞降温阈值 (°C) |
| CPU 占空比 (`Duty`) | `0x0F20 ..= 0x0F2F` | **写入值为 `percent * 2` (`0..=200`)** |
| GPU 升温点 (`TempUp`) | `0x0F30 ..= 0x0F3F` | 16 个温度阈值 (°C) |
| GPU 降温点 (`TempDown`) | `0x0F40 ..= 0x0F4F` | 16 个迟滞降温阈值 (°C) |
| GPU 占空比 (`Duty`) | `0x0F50 ..= 0x0F5F` | **写入值为 `percent * 2` (`0..=200`)** |
| 曲线状态与控制 | `0x0F5D` (`STATUS1`), `0x0F5E` (`STATUS2`), `0x0F5F` (`CTRL`) | 刷新默认表：`0xF5F = mode`, `0xF5D = 0xFD`, `0xF5E = 0xC9` |
| 自定义曲线总开关 | `0x07C6` (`ADDR_AP_OEM_BYTE6`) | 启用/关闭 RamFan1p5 自定义曲线 |

### 3.4 电池健康充电保护

| 寄存器 | 地址 | 位定义 / 含义 |
| :--- | :--- | :--- |
| `ADDR_AP_OEM_BYTE4` | `0x07A6` | `Bit4` + `Bit5` 控制三档保护：High/充满 `(0, 0)`、Middle/均衡 `(1, 0)`、Low/养护 `(0, 1)` |
| 充电上限 / 下限 | `0x07B9` / `0x07D0` | 精细阈值寄存器（按机型支持情况启用） |

### 3.5 单区键盘背光 (`SingleZone`, `KeyboardType = 1`)

| 寄存器 | 地址 | 位定义 / 含义 |
| :--- | :--- | :--- |
| `ADDR_SINGLEKBL_ENABLE` | `0x078C` | 开关与 0~4 级亮度编码（Bit4~Bit7 组合，实测当前值 `0x62`） |
| RGB 颜色通道 | `0x0769` (R) / `0x076A` (G) / `0x076B` (B) | 写入各通道亮度等级，默认色位于 `0x076C..0x076E` |
| `ADDR_TRIGGER_BYTE` | `0x0767` | 写完 RGB 后将 `Bit5 (0x20, RGBKeybaord_Trigger)` 置 `1` 触发硬件生效 |

---

## 4. 安全边界与互斥规则

1. **禁止触碰 BIOS 刷写**：不实现 `BIOS_OTA` 或未知 EC 地址盲写。
2. **风扇曲线安全护栏**：写入 `RamFan1p5` 曲线时强制校验单调递增，高温段（如 >=85°C）强制保底最低占空比，避免静默过热。
3. **防止与原厂服务抢写 EC**：正式控制写入前需检测 `GCUService.exe` / `GamingCenter3_Cross.exe` 是否运行并提醒用户暂停原厂后台。
