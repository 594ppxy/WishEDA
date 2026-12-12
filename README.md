# PCB Agent 0.5

Rust 终端原型。模型并行研究与嘉立创专业版只读检查。#嘉立创EDA AI生态热身赛

## 构建和离线验收

安装 Rust stable，在项目根目录执行以下命令。模拟测试使用 Linux、Python 3 和回环端口。

```sh
cargo build --locked
python3 tests/smoke.py
```

| 验收项 | 模拟测试预期 |
|---|---|
| 动态并发 | 四个模型请求同时到达屏障，资料命中 sample.md 第一行 |
| EDA 请求 | 两次板查询只调用一次 CLI，DRC 与板查询互斥 |
| 并发探测 | 1、2、4、8 路返回各自 ID |

## 真实工程

打开目标 PCB 标签，保持当前文档稳定。以下以 Bash 为例。

```sh
export EDA_CLI=lceda-pro
target/debug/pcb-agent sessions
export PCB_SESSION='从会话列表取 sessionId'
target/debug/pcb-agent board
target/debug/pcb-agent drc
target/debug/pcb-agent probe
```

可将 EDA_CLI 设为可执行文件绝对路径。board 返回文档和器件原始坐标。drc 请求详细违规列表。probe 单独绕过队列，用定时等待 200 ms 的版本查询测同一会话的异步重叠。观察 start/end 区间和请求 ID，elapsed_ms 包括进程启动。区间重叠仅说明该脚本能交错执行。工程操作的并发能力仍需另测。

## 独立 Agent

设置 PCB_URL 为完整 OpenAI 兼容 chat/completions 地址，PCB_MODEL 为模型名。按供应商要求通过环境变量 PCB_API_KEY 提供密钥。PCB_DOCS 可选，指向本地 UTF-8 txt/md 资料目录。模型服务会收到任务、命中文本或工程查询结果。取消 PCB_SESSION 可禁用工程工具。

```sh
export PCB_JOBS=3
target/debug/pcb-agent ask '并行查阅 VIN 和 VOUT 的布局要求，引用文件及行号'
target/debug/pcb-agent ask '检查当前板的器件和 DRC，列出待核实项'
```

规划器输出 1 到 8 项独立任务，每项执行一个工具后调用一次模型，按批并发。规划和研究响应须为纯 JSON。每次 ask 独立缓存同类查询，互斥范围仅限本进程。运行时切换文档或人工改板可能导致两次查询版本不一致。超过 32000 字节的 EDA 数据会返回上下文超限。当前只支持本地文本检索，生产导出尚待开发。

## 0.2 实机操作

JLCEDA Pro 4.1.128。选择一个 PCB 标签页并设置 PCB_SESSION。以下命令使用编辑器 API 原始坐标。audit 将器件位置和 DRC 详细结果合并为一次 invoke。board 输出 doc.tabId、parts[].id 和锁定状态。

```sh
target/debug/pcb-agent audit
target/debug/pcb-agent move "$TAB_ID" "$PART_ID" 500 500 550 500
python3 tests/replay.py
```

move 是显式命令，直接修改当前画布。参数依次是标签 ID、图元 ID、原 X/Y、目标 X/Y。只在独立副本中测试未布线器件。程序检查标签、锁定状态及原坐标，回读移动结果并返回前后 DRC。它不判断布线连接影响，不自动回滚或调用保存。超时或修改后复验失败时先重新读取画布。ask 仅有读取权限。

evidence 记录独立工程 PilotLocalTest95 的实际输出。测试中用编辑器保存并重新打开 PCB，C1 的 X 从 500 变为 550。测试板故意保留交叉线。replay.py 仅校验已保存的证据。

## 0.3 原生作业

在测试工程副本上用 board 取得 doc.tabId，设置 TAB_ID。下列命令分别启动全板布局、保留已有走线的极速布线、查询已有作业。先等前一项结束再启动下一项，同一会话只运行一个写入进程。

```sh
target/debug/pcb-agent layout "$TAB_ID"
target/debug/pcb-agent route "$TAB_ID"
target/debug/pcb-agent status "$TAB_ID" "$JOB_ID"
```

提交后 stderr 给出查询命令。最多查询 11 次，若仍在运行或查询中断，在原会话中用 status 继续查询。请勿重复提交。任务结束后回读当前板和 DRC，之后的 status 也会重新采集现场。作业完成仅表示编辑器结束执行。命令不会主动保存。自动操作通过显式 CLI 启动，ask 保持只读。

4.1.128 回放样例位于 evidence。缺板框时返回失败。补上闭合板框和两个 SIGNAL 焊盘后，布线新增一条线，DRC 由 5 项降至 3 项。板上保留 A、B 交叉走线。运行 python3 tests/replay.py 校验记录。

## 0.4 单器件位置优化

仅用于独占的测试副本和未布线器件。board 返回 TAB_ID 和 PART_ID。最后三项是目标 X、Y 和正网格间距，均使用 EDA 原始坐标。

```sh
target/debug/pcb-agent optimize "$TAB_ID" "$PART_ID" 100 650 60
```

Rust 按器件原点到指定目标点的欧氏距离排序，在 5×5 网格内最多试验九个严格改善的位置。编辑器逐次移动并运行 DRC。以规则、网络、层和对象组合及重复次数比对违规项，忽略动态错误编号。第一个无新增违规的改善位置留在画布。拒绝后恢复该器件位置并比对 DRC 基线。超时、接口异常或人工切换文档后应先检查现场。此操作没有全工程事务保护，不校验焊盘路径、布线影响、违规严重程度或所有机械约束。ask 仍为只读。

4.1.128 测试副本 C1 的目标点刻意设在独立焊盘中心以触发冲突。第二轮同一目标改用步长 1，全部失败后独立 audit 确认位置。运行 cargo test 和 python3 tests/replay.py 验证排序与实测记录。

## 0.5 官方 CLI 接入

先在本机安装所选 CLI 并加入 PATH。登录由官方程序交互处理。每次 ask 用 PCB_PROVIDER 选择后端，默认 api，原有 API 配置继续有效。以下命令使用 Bash。

```sh
export PATH="$PWD/target/debug:$PATH"
unset PCB_MODEL
pcb-agent login gpt
PCB_PROVIDER=gpt pcb-agent ask '列出电源布局审查步骤'

pcb-agent login claude
PCB_PROVIDER=claude pcb-agent ask '列出电源布局审查步骤'

pcb-agent login dsh
PCB_PROVIDER=dsh pcb-agent ask '列出电源布局审查步骤'
```

gpt 启动 codex login。远程或无浏览器的终端可用 `pcb-agent login gpt --device-auth`，按 Codex 提示在官方页面操作；若设备授权被帐号策略关闭，本程序不会绕过。claude 启动 claude auth login。两者允许通过 PCB_MODEL 指定模型。dsh 启动 dsh web 配置页，配置完成后退出服务或另开终端。按官方文档为 headless 配置可用模型，可能需要 API Key。Web 与 headless 配置可能独立。详见 https://github.com/deepseek-ai/deepseek-harness/blob/master/apps/cli/README.md 。

CLI 模式按阶段启动外部进程，默认 PCB_JOBS=1。Codex 用只读沙箱，Claude 禁用工具。DSH 按 headless 配置运行，提示作为命令行参数传入，会话可能持久化。仅在可信工作目录和配置中使用。账号授权、计费与可用模型由各 CLI 及供应商决定。python3 tests/providers.py 使用替身验证调用链。

## 只读 PCB 审查（开发版）

`review` 使用和 `ask` 相同的模型配置。可选的 `PCB_DOCS` 指向
存放可信工程参考资料的目录；文件命中按文件名和行号排序。设置
`PCB_JOBS=2` 可让独立研究任务并行；默认 HTTP 后端 3 路，CLI 后端 1 路。

```sh
# 对当前 PCB 标签做一次板数据和 DRC 联合采集，不移动器件、不保存。
pcb-agent review '检查输入电容布局，引用资料并列出待核实项' > review.json

# 回放历史快照，不启动 EDA。仍需要一个模型后端。
pcb-agent review --snapshot evidence/before.json '检查这个历史板的 DRC' > replay.json
```

JSON 分开记录原始审查证据（`audit`）、每项资料命中与模型分析（`tasks`）
以及模型摘要和限制（`model_summary`、`limitations`）。`audit.source`
区分实时采集和回放。一个审查流程只采集一次，所有板／DRC 研究共用该结果。
`collected` 表示流程没发现缺失，不代表电路通过检查或可投产；`partial`
表示有未取得的证据、失败任务、无资料命中或摘要缺失。自动化应检查这些字段，
不能只看退出码。执行期间不要切换或编辑板。模型供应商会收到任务及相关
证据；不要将未获授权的工程或资料发送给第三方。JSON 也可能包含工程数据。

离线验收：`cargo build --locked && python3 tests/review.py`。该脚本使用
替身模型及 EDA；回放使用已归档的历史快照，不等于重新连接真实 EDA。
