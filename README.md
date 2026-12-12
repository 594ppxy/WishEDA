# PCB Agent 0.1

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

规划器输出 1 到 8 项独立任务，每项执行一个工具后调用一次模型，按批并发。规划和研究响应须为纯 JSON。每次 ask 独立缓存同类查询，互斥范围仅限本进程。运行时切换文档或人工改板可能导致两次查询版本不一致。超过 32000 字节的 EDA 数据会返回上下文超限。当前只支持本地文本检索，PCB 写入、自动布线和生产导出尚待开发。
