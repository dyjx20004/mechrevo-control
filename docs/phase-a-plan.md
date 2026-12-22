# 阶段 A 实施规划：GM5HG0A 硬件控制后端与安全护栏原型（Python）

> 对应三阶段路线中的 **阶段 A**：在 `prototype/` 下构建纯 Python（零第三方依赖）本地真机硬件接口服务，验证 `\\.\ACPIDriver` + `nvml.dll` + 安全护栏与 HTTP 契约，为阶段 B（Web 实时预览）提供真机数据源，并为阶段 C（Rust `hw-core`）提供精准协议参考。

## 1. 环境基线与设计约束

- **目标机型**：MECHREVO Yilong15Pro (`GM5HG0A`)，`ProjectID (0x0740) == 0x19 (25)`
- **运行环境**：Windows 11 + Python 3.13（**严禁引入第三方 pip 依赖**，仅使用标准库 + `ctypes`）
- **核心硬件通道**：
  - EC 直连：`ctypes` 调用 `kernel32.CreateFileW(r"\\.\ACPIDriver", ...)` + `DeviceIoControl`（读 `0x9C40A488` / 写 `0x9C40A48C`），已实测普通权限直接可用；全总线必须加全局互斥锁并保持 `>= 10ms` 最小读写间隔。
  - GPU 遥测：`ctypes` 直连 `C:\Windows\System32\nvml.dll`（已实测可用）。
  - 系统与电源：`ctypes` 调用 `GetSystemPowerStatus`、`GetSystemTimes`、`GlobalMemoryStatusEx`。
- **绝对安全红线**：
  1. 服务端默认以 **`read_only = True` 只读模式** 启动，未显式解锁前拦截一切 EC 写入。
  2. 仅允许操作白名单寄存器，**严禁未知地址盲写、严禁 BIOS 刷写**。
  3. 写入前强制校验 `ProjectID == 0x19` 且无原厂控制进程（`GCUService.exe` / `GamingCenter3_Cross.exe` / `GCUBridge.exe`）抢写冲突。
  4. 自动化测试仅可在 `Mock` 总线上测试写入逻辑；实机冒烟测试严格保持**零 EC 写入**，实机写入验证留待人工单步验收。

---

## 2. 目录结构规划

```text
d:\ai-work\mechrevo-control\
├── docs/
│   ├── gm5hg0a-hardware-protocol.md   # 硬件协议备忘录（A0 阶段补齐缺口）
│   └── phase-a-plan.md                # 本文档
└── prototype/
    ├── __init__.py
    ├── server.py                      # ThreadingHTTPServer 入口（默认 127.0.0.1:18765）
    ├── smoke_readonly.py              # 实机零写入只读冒烟验收脚本
    ├── hw/
    │   ├── __init__.py
    │   ├── registers.py               # EC 寄存器常量、位掩码与白名单定义
    │   ├── ec_bus.py                  # ACPIDriver ctypes 直连 + 串行锁/节流 + MockEcBus
    │   ├── nvml_reader.py             # nvml.dll ctypes 遥测（含优雅降级）
    │   ├── sys_reader.py              # CPU/内存/电池/原厂冲突进程检测
    │   ├── telemetry.py               # 聚合实时遥测与可读状态快照
    │   ├── guard.py                   # 安全护栏校验（机型/只读锁/冲突/功耗墙/风扇曲线/审计）
    │   └── controller.py              # 受护栏保护的写入控制器（模式/强冷/曲线/电池/键盘灯）
    ├── logs/                          # 运行期审计日志 audit.jsonl（纳入 .gitignore）
    └── tests/
        ├── test_ec_protocol.py        # 字节序、占空比编解码、Mock EC 读写单测
        ├── test_guard.py              # 安全护栏边界与拦截单测
        └── test_http_api.py           # HTTP REST API 契约与状态码单测（Mock 模式）
```

---

## 3. 分阶段里程碑与任务清单

### 里程碑 A0：Git 基线与协议缺口只读核实

1. **初始化版本控制基线**：
   - 在项目根目录执行 `git init`，补充 `.gitignore`（忽略 `__pycache__/`、`*.pyc`、`prototype/logs/`），提交初始脚手架与文档作为基线 commit。
2. **只读核实 4 项协议待定细节**（通过只读分析本机 `C:\Program Files\OEM\机械革命电竞控制台\UniwillService\MyControlCenter\GCUService.exe` 与 `UserFanTables\DefaultFanTable_*.json`，严禁写入 EC）并回填至 `docs/gm5hg0a-hardware-protocol.md`：
   - **CPU / GPU 温度寄存器**：核实 EC `0x043E`（当前实测 59°C）、`0x044F`（当前实测 52°C）或其它温度传感寄存器的确切定义与编码规则。
   - **`0x07C6` (`ADDR_AP_OEM_BYTE6`)**：确认启用/关闭 `RamFan1p5` 自定义曲线的确切 Bit 位掩码。
   - **`0x078C` (`ADDR_SINGLEKBL_ENABLE`)**：确认单区键盘背光开关及 0~4 级亮度的完整位编码（当前实测值 `0x62`）。
   - **性能模式与功耗墙写入顺序**：核实 `0x0751` / `0x07AB` / `0x0783..0x0785` 的联动顺序与边界（实机已读出默认表单位为 1W：Office `35/35/70W`、Gaming `65/65/100W`、Turbo `90/90/100W`）。

### 里程碑 A1：硬件抽象层与只读遥测（`prototype/hw/`）

1. **`registers.py`**：集中定义全部寄存器地址、位掩码、合法写入白名单（禁止任何不在白名单内的写操作）。
2. **`ec_bus.py`**：
   - `AcpiEcBus`：打开 `\\.\ACPIDriver`，提供 `read_byte(addr)` / `write_byte(addr, val)` / `read_block(addrs)`；全局 `threading.Lock` 串行保护，每次访问间隔 `>= 10ms`；构造时可检查 `0x0740 == 0x19`。
   - `MockEcBus`：预置与本机实测一致的初始寄存器镜像（`0x0740=0x19`、双风扇 RPM、默认功耗表等），用于离线与自动化测试。
3. **`nvml_reader.py`**：
   - 动态加载 `C:\Windows\System32\nvml.dll`，读取 GPU 名称、温度（°C）、实时功耗（W）、GPU/显存利用率（%）、显存已用/总量（MB）、核心频率（MHz）。
   - 支持优雅降级（DLL 缺失、驱动休眠或调用失败时返回 `available: false` 与错误信息，不抛未捕获异常）。
4. **`sys_reader.py`**：
   - CPU 利用率（`GetSystemTimes` 差分计算）、逻辑核数、内存总量/已用/占比（`GlobalMemoryStatusEx`）。
   - 电池与供电状态（`GetSystemPowerStatus` 结合 EC `0x04AB` 电量百分比）。
   - 原厂冲突检测：检查 `GCUService.exe`、`GamingCenter3_Cross.exe`、`GCUBridge.exe` 是否在运行，返回冲突进程列表。
5. **`telemetry.py`**：
   - 聚合输出 `get_telemetry()`（高频监控字段）与 `get_state()`（当前可控配置状态）。
   - **特别注意字节序**：
     - CPU 主风扇：`((ec[0x0464] << 8) | ec[0x0465])`
     - GPU 副风扇：**非连续降序** `((ec[0x046C] << 8) | ec[0x046B])`

### 里程碑 A2：安全护栏与受控写入（`guard.py` + `controller.py`）

1. **`guard.py` 安全校验规则**：
   - **写前四重门禁**：① 寄存器在白名单内；② `ProjectID == 0x19`；③ `read_only == False`；④ 无原厂控制进程冲突。
   - **功耗墙校验**：`15 <= pl1 <= pl2 <= pl4 <= 100`（W），且 `pl1 <= 90`、`pl2 <= 90`（对齐本机默认 Turbo 表上限 `90/90/100W`）。
   - **风扇曲线校验（`RamFan1p5`, 16 档）**：
     - 每个曲线包含 16 档 `{up_t, down_t, duty}`，其中 `duty` 为百分比 `0..=100`（写入 EC 时转换为 `duty * 2` 即 `0..=200`）；未使用尾部槽位温度填 `255`（对齐官方 `DefaultFanTable_*.json` 规范）。
     - 有效档位内 `up_t` 与 `duty` 必须单调非递减；迟滞关系合法（依据 A0 核实的 `UpT`/`DownT` 语义校验）。
     - **高温保底红线**：凡温度达到 `>= 85°C` 的有效区间（含最高温档），占空比强制 `>= 75%`，防止静默过热。
   - **审计日志**：所有写操作（含被拦截的尝试）追加记录 JSON Lines 到 `prototype/logs/audit.jsonl`（时间戳、动作、目标寄存器、写前值、写后回读值、状态/原因）。
2. **`controller.py` 控制能力**：
   - `set_performance_mode(mode, pl1=None, pl2=None, pl4=None)`：支持 `office` / `gaming` / `turbo` / `custom`，含回读校验。
   - `set_fan_boost(enabled)`：读写 `0x0751` Bit6（保留其余无关位）。
   - `set_fan_curve(cpu_points, gpu_points, enable=True)` & `reset_fan_curve_default(mode)`：写入 16 档表或触发默认表刷新（`0x0F5F/0x0F5D/0x0F5E`）。
   - `set_battery_mode(mode)`：读写 `0x07A6` Bit4/Bit5（`high` 充满 / `middle` 均衡 / `low` 养护）。
   - `set_keyboard_backlight(enabled, brightness, rgb)`：按 A0 核实编码写 `0x078C`、`0x0769..0x076B` 并置 `0x0767` Bit5 触发。

### 里程碑 A3：本地 HTTP 服务与自动化验收（`server.py` + `tests/`）

1. **HTTP API 契约（默认 `http://127.0.0.1:18765`，全量 JSON + CORS 头）**：
   - `GET /api/health`：运行状态、`mode` (`live`/`mock`)、`read_only`、`project_id`、`driver_ok`、`nvml_ok`、`conflicts`
   - `GET /api/telemetry`：实时遥测（CPU/GPU 温度与负载、GPU 功耗/显存/频率、双风扇 RPM、内存、电池）
   - `GET /api/state`：当前模式、强冷、功耗墙与官方默认表、电池保护、键盘背光、当前 16 档风扇表与官方默认参考表
   - `GET /api/audit?limit=50`：最近审计日志
   - `POST /api/safety/write-lock`：`{"read_only": false, "confirm": "UNLOCK_EC_WRITE"}` 显式开关只读锁
   - `POST /api/control/mode`：切换性能模式 / 功耗墙
   - `POST /api/control/fan-boost`：切换一键强冷
   - `POST /api/control/fan-curve`：写入自定义 16 档曲线或 `{"action": "reset_default", "mode": "gaming"}`
   - `POST /api/control/battery-mode`：切换电池保护档位
   - `POST /api/control/keyboard`：控制单区背光
   - 统一响应包络：`{"ok": true/false, "data": ..., "error": {"code": "...", "message": "..."} | null}`
2. **启动参数**：`python -m prototype.server [--host 127.0.0.1] [--port 18765] [--mock] [--allow-write]`（默认 `--host 127.0.0.1 --port 18765`，默认只读）。
3. **测试与验收标准**：
   - `python -m unittest discover -s prototype/tests -v` 在 Mock 模式下 **100% 通过**（重点覆盖 GPU 风扇降序拼接、占空比 `*2`、四重安全门禁、高温曲线拦截、HTTP 接口错误码）。
   - `python prototype/smoke_readonly.py` 在真机上 **零写入** 跑通：验证 `ProjectID == 25`、双风扇 RPM 读数合理、RTX 4060 NVML 数据正常、电量与内存数据正常、原厂冲突检测正常、默认只读状态下调用写入接口返回 `403 READ_ONLY_LOCKED`。
   - 所有真机实际写入测试（如切换强冷、键盘灯等）待阶段 A 代码验收完成后，在用户确认下逐项单步验证。
