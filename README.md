# mechrevo-control · 机械革命 40 系控制台

轻量级原生 **Rust + GPUI** 桌面硬件控制台，专为 **机械革命 RTX 40 系笔记本（同方模具）** 设计，替代臃肿的原厂控制中心。

> **技术栈**：`Rust 2024` · `gpui 0.3.0` · `gpui-component 1.1.0` · `tray-icon 0.28.0` · `windows 0.62` · 免运行库 `+crt-static` 单文件  
> **最新发行版**：[v0.1.1 Release](https://github.com/dyjx20004/mechrevo-control/releases/tag/v0.1.1)

---

## 机型适配说明

| 系列 / 机型 | `ProjectID` (`0x0740`) | 当前状态 |
| :--- | :--- | :--- |
| 机械革命 翼龙 15 Pro（`GM5HG0A`，Ryzen 7 8845H + RTX 4060 Laptop） | `0x19` | **实机完整验证**（可读写控制） |
| 其他机械革命 RTX 40 系同方模具机型 | 非 `0x19` | 默认**安全只读观察态**（欢迎提交 `hw_verify` 只读快照一起适配） |

> 安全第一：EC 写入门禁目前严格校验 `ProjectID == 0x19`；在其他 40 系机型上可放心运行查看温度、风扇转速、GPU/电池状态与使用纯 Windows API 功能（刷新率、亮度、睿频、电源模式、无线开关），绝不会盲写未知 EC 寄存器。

---

## 核心特性（v0.1.1）

- **Obsidian Prism 烟熏黑曜 UI**：
  - 默认旗舰皮肤 `Obsidian`（保留 `IceBlade` / `CyberGlass` / `MechaHud` 实时热切换），支持深浅色模式与 4 档背景微光浓度（`0% / 35% / 70% / 100%`）；
  - 全站统一 **分段胶囊滑块（`SegmentedSlider`）**、**紧凑步进胶囊（`StepperPill`）** 与编号式机能分组头（`01 / ...`）。
- **实时遥测仪表盘**：
  - CPU Thermal Zone 原生 PDH C API 温度、NVML 独显遥测（支持 D3Cold 休眠自动恢复）、双风扇 RPM（含副风扇非连续降序地址 `0x046C/0x046B`）、SBS 电池真实温度与循环次数、电池深度健康度、NVMe 磁盘型号与温度。
- **性能模式、功耗墙与 Windows 电源联动**：
  - `办公静音` / `均衡游戏` / `狂暴释放` / `自定义模式` + 一键强冷；
  - 自定义 CPU 功耗墙 `PL1` / `PL2` / `PL4`（`15..=100W` 硬护栏 + 非 Custom `0/0/0` 哨兵自动回退参考值）；
  - 3 档 **CPU 睿频策略**（`PERFBOOSTMODE`）与 3 档 **Windows 电源模式**（Overlay Scheme，免管理员、零 EC 风险），支持随性能模式自动同步。
- **16 档交互式风扇曲线编辑器**：
  - `RamFan1p5` 可视化拖拽画布（`≥85°C && <75%` 红色禁区、`10°C/20%` 网格、官方参考虚线、实时温度竖线、脏草稿防轮询覆盖）；
  - 内置 4 套一键安全预设（`静音办公` / `均衡游戏` / `低温狂暴` / `极寒满载`），选中档位即时大白话解读（升/降温触发与迟滞温差）与 3 列调校参考建议。
- **电池养护与插电 / 拔电全套自动化**：
  - 三档电池健康保护（`0x07A6` 读改写保留低位），支持**记住上次策略并在启动时自动恢复**（瞬时解锁写入校验后立刻恢复只读锁）；
  - AC / DC 电源插拔边沿自动联动：性能模式、屏幕刷新率、键盘背光、CPU 睿频与 Windows 电源模式，卡片内附当前实时值对照与一键测试应用。
- **显示、亮度与快捷开关**：
  - 主显示器刷新率快速切换（`60 / 120 / 240 Hz`）、出厂 ICC 校色切换、`dGPU 周期` 独显重置；
  - 内屏亮度连续滑块 + `StepperPill`（WMI 异步下发，松手写入）；
  - Wi-Fi / 蓝牙（WinRT `Radio`）、麦克风一键静音（Core Audio）与触摸板状态/设置入口。
- **轻量化与桌面体验**：
  - 关闭窗口销毁界面并降频至 `5s` 轮询驻留托盘；`--minimized` 冷启动零窗口；
  - **单实例重复启动自动唤醒托盘已有窗口**，杜绝双开抢写 EC；
  - 按需 UAC「一键结束 OEM 冲突进程/服务」（仅本次停止，不改开机启动类型）；
  - 6 尺寸内嵌高清图标、开机静默自启（强制只读）、桌面快捷方式创建、WMI 热键独立线程与 OSD 轻提示。

---

## 快速下载与使用

1. 前往 [Releases](https://github.com/dyjx20004/mechrevo-control/releases/latest) 下载 `mechrevo-control-v0.1.1-win64-gm5hg0a.zip` 并解压。
2. 直接双击运行 `mechrevo-control.exe`（启动默认只读锁定，可安全查看所有传感器与使用系统级快捷开关）。
3. 若本机原厂控制台仍在运行，点击顶部横幅 **「一键结束冲突」** 后，在顶栏点击 **「解锁控制」** 即可切换性能模式、风扇曲线、充电策略与单区键盘背光。

### CLI 参数

| 参数 | 说明 |
| :--- | :--- |
| `--mock` | 使用 `MockEcBus` 与模拟 GPU 遥测，无需驱动即可体验全部 UI |
| `--read-only` | 强制禁用底层总线写入能力（仅只读观察） |
| `--allow-write` | 兼容旧快捷方式参数（当前默认已支持窗口内按钮确认解锁） |
| `--audit-path <path>` | 自定义 JSONL 审计日志路径 |
| `--minimized` | 冷启动零窗口直接驻留系统托盘（降频 `5s` 轮询） |

---

## 硬件协议核实状态（`GM5HG0A`）

| 项目 | 寄存器 / 来源 | 状态 | 说明 |
| :--- | :--- | :--- | :--- |
| 机型标识 | `0x0740 == 0x19` | **VERIFIED** | 写前门禁强校验，非 GM5HG0A 锁定 |
| 双风扇 RPM | CPU `0x0464/0465`, GPU `0x046C/046B` | **VERIFIED** | GPU 副风扇为非连续降序地址 |
| 性能模式与 PL | `0x0751` / `0x0726` / `0x0783..85` | **VERIFIED** | RamFan1p5 实际路径；禁止写 `0x07AB` |
| RamFan1p5 曲线 | `0x07C6 Bit2` + `0x0F00..0x0F5F` | **VERIFIED** | 占空比 `×2`，写前清位并保留 Whisper 低两位 |
| 电池保护模式 | `0x07A6 Bit4/Bit5` | **VERIFIED** | 实机验证读改写保留低位 `0x09 -> 0x29` |
| 电池温度 / 循环 | `0x04A2/04A3` / `0x04A6/04A7` | **VERIFIED** | 16 位小端 `0.1K` 与 16 位小端循环次数 |
| 单区键盘开关/亮度 | `0x078C`（`Bit1` / `Bits7:5` / `Bit4`） | **VERIFIED** | 开关已实测；`Bit4` 为 EC 自动清零提交位 |
| CPU 温度 | Windows Thermal Zone (PDH C API) | **VERIFIED** | 大写 `\_TZ.TZ01` 高精度 `0.1K` 读数 |
| EC 温度候选 | `0x043E` / `0x044F` | **UNVERIFIED** | 仅作只读诊断候选 |
| 单区键盘 RGB | `0x0767` / `0x0769..6B` | **UNVERIFIED** | 实机未变色，永久拦截写入 |
| 旧版模式索引 | `0x07AB` | **UNVERIFIED** | 非本机路径，永久拦截写入 |

完整逆向与实测报告：
- [docs/gm5hg0a-hardware-protocol.md](docs/gm5hg0a-hardware-protocol.md)
- [docs/oem-5.17.51.48-diff.md](docs/oem-5.17.51.48-diff.md)
- [docs/kb-078c-verify.md](docs/kb-078c-verify.md)

---

## 安全护栏

1. **默认只读锁定**：启动后软件锁默认开启，需在窗口内确认解锁后才可向白名单寄存器写入。
2. **四重写入门禁**：软件只读锁 → `UNVERIFIED`/白名单 → `ProjectID == 0x19` → 原厂冲突进程检测（fail-closed）。
3. **退出保护**：崩溃/退出钩子仅重锁只读，绝不盲写 EC。
4. **全量审计**：所有写入、拦截与回读异常均追加记录至 JSONL 审计日志。

---

## 从源码构建

```powershell
# 全量单测（纯 Mock，零实机 EC 写入）
cargo test --workspace
cargo check --workspace --examples

# 编译 +crt-static 静态单文件 release 成品
cargo build --release -p app-ui

# 实机只读快照工具（欢迎其他 40 系机型提交输出协助适配）
cargo run -p hw-core --example hw_verify -- snapshot
```

---

## 仓库结构

- `crates/hw-core`：零 UI 依赖的硬件核心控制库、四重门禁护栏与 `examples/hw_verify.rs`。
- `crates/app-ui`：GPUI 原生桌面客户端（`AppHost` 全局保活 + 托盘 + 6 大视图 + 系统 API 快捷控制）。
- `fixtures/protocol_parity.json`：黄金差分测试夹具。
- `prototype/`：早期 Python 与 Web 原型（保留对照参考）。

---

## 许可证与免责声明

- 本项目采用 **[MIT + NO CLAUDE License (MITNC-1.0)](LICENSE)**（参考自 [`the-shop/mitnc`](https://github.com/the-shop/mitnc)，SPDX: `LicenseRef-MITNC-1.0`）：除明确排除的 Anthropic / Claude 相关主体外，任何人均可自由使用、修改、分发与商用本代码。
- 本项目属于**非官方社区项目**，与机械革命（MECHREVO）及同方（TongFang）无任何隶属或官方合作关系。
- 涉及 EC 寄存器写入存在一定硬件风险，请严格按默认安全护栏使用，作者不对因不当修改导致的任何设备异常承担责任。
