# mechrevo-control

轻量级原生 **Rust + GPUI** 硬件控制台，专为 **机械革命翼龙 15 Pro（`GM5HG0A`，Ryzen 7 8845H + RTX 4060 Laptop 8GB）** 设计，替代臃肿的原厂控制中心。

> 技术栈：`Rust 2024` · `gpui 0.3.0` · `gpui-component 1.1.0` · `tray-icon 0.28.0` · `windows 0.62` · `+crt-static` 静态单文件

---

## 核心特性

- **实时遥测仪表盘**：CPU 占用/候选温度、NVIDIA NVML GPU 温度/功耗/频率/显存（支持 D3Cold 休眠自动恢复）、双风扇 RPM（含副风扇非连续降序地址 `0x046C/0x046B`）、物理内存与电池电量/SBS 真实温度/循环次数。
- **性能模式与功耗墙**：`Office` / `Gaming` / `Turbo` / `Custom`（PL1/PL2/PL4 `15..=100W` 硬护栏 + 非 Custom `0/0/0` 哨兵自动回退参考值）。
- **16 档交互式风扇曲线**：`RamFan1p5` 可视化拖拽编辑器（`≥85°C && <75%` 红色禁区、`10°C/20%` 网格、官方参考虚线、实时温度竖线、脏草稿防轮询覆盖）。
- **电池保护与显示刷新率**：三档电池健康保护（`0x07A6` 读改写保留低位）；纯 Win32 `2560×1600` 刷新率快速切换（`60 / 120 / 240 Hz`）、AC/DC 自动切换与性能模式联动。
- **轻量系统托盘与开机自启**：关闭窗口自动**销毁 GPUI 窗口释放 GPU 资源**并降频至 `5s` 轮询；`--minimized` 冷启动零窗口驻留托盘；`HKCU\...\Run` 开机静默自启（严禁附加 `--allow-write`）。
- **WMI 热键独立线程**：订阅 `AcpiTest_EventULong`（与 GPUI 主线程隔离，零 COM 冲突，仅刷新状态不盲写 EC）。

---

## 硬件协议核实状态

| 项目 | 寄存器 / 来源 | 状态 | 说明 |
| :--- | :--- | :--- | :--- |
| 机型标识 | `0x0740 == 0x19` | **VERIFIED** | 写前门禁强校验，非 GM5HG0A 锁定 |
| 双风扇 RPM | CPU `0x0464/0465`, GPU `0x046C/046B` | **VERIFIED** | GPU 副风扇为非连续降序地址 |
| 性能模式与 PL | `0x0751` / `0x0726` / `0x0783..85` | **VERIFIED** | RamFan1p5 实际路径；禁止写 `0x07AB` |
| RamFan1p5 曲线 | `0x07C6 Bit2` + `0x0F00..0x0F5F` | **VERIFIED** | 占空比 `×2`，写前清位并保留 Whisper 低两位 |
| 电池保护模式 | `0x07A6 Bit4/Bit5` | **VERIFIED** | 读改写保留低位（实机观测 `0x09`） |
| 电池温度 / 循环 | `0x04A2/04A3` / `0x04A6/04A7` | **VERIFIED** | 16 位小端 `0.1K` 与 16 位小端循环次数 |
| EC 温度候选 | `0x043E` / `0x044F` | **UNVERIFIED** | GPU 优先取 NVML；CPU 仅作只读候选 |
| 单区键盘背光 | `0x078C` / `0x0767` / `0x0769..6B` | **UNVERIFIED** | 实机 `0x62/0x60` 均 `Bit4=0`，永久拦截写入 |
| 旧版模式索引 | `0x07AB` | **UNVERIFIED** | 非本机路径，永久拦截写入 |

完整逆向文档见 [docs/gm5hg0a-hardware-protocol.md](docs/gm5hg0a-hardware-protocol.md) 与 [docs/oem-5.17.51.48-diff.md](docs/oem-5.17.51.48-diff.md)。

---

## 安全护栏

1. **默认硬只读启动**：不带 `--allow-write` 时底层总线在调用 `DeviceIoControl` 之前拦截所有写入。
2. **四重写入门禁**：`read_only` 软件锁（需口令 `UNLOCK_EC_WRITE`）→ `UNVERIFIED`/白名单 → `ProjectID == 0x19` → 原厂冲突进程检测（fail-closed）。
3. **退出保护**：崩溃/退出钩子仅重锁只读，绝不盲写 EC。
4. **全量审计**：所有写入/拦截/回读异常追加记录至 JSONL 审计日志。

---

## 构建与运行

```powershell
# 全量单测（纯 Mock，零实机 EC 写入）
cargo test --workspace
cargo check --workspace --examples

# 编译 +crt-static 静态单文件 release 成品
cargo build --release -p app-ui

# 默认硬只读真机模式（零 EC 写入）
.\target\release\mechrevo-control.exe

# 模拟演示模式（含 RTX 4060 Mock 遥测）
.\target\release\mechrevo-control.exe --mock

# 零窗口冷启动静默驻留托盘（默认硬只读）
.\target\release\mechrevo-control.exe --minimized

# 实机只读快照工具
cargo run -p hw-core --example hw_verify -- snapshot
```

### CLI 参数

| 参数 | 说明 |
| :--- | :--- |
| `--mock` | 使用 `MockEcBus` 与模拟 GPU 遥测，无需驱动即可体验全部 UI |
| `--allow-write` | 允许底层总线进入可写能力（运行时仍默认软只读锁定） |
| `--audit-path <path>` | 自定义 JSONL 审计日志路径 |
| `--minimized` | 冷启动零窗口直接驻留系统托盘（降频 `5s` 轮询） |

---

## 仓库结构

- `crates/hw-core`：零 UI 依赖的硬件核心控制库、四重门禁护栏与 `examples/hw_verify.rs`。
- `crates/app-ui`：GPUI 原生桌面客户端（`AppHost` 按需建窗/销毁窗口 + 系统托盘 + 5 大视图）。
- `fixtures/protocol_parity.json`：黄金差分测试夹具。
- `prototype/`：早期 Python 与 Web 原型（保留对照参考）。

