# Texas Hold'em 多语言游戏项目实施方案

> 版本：1.0 ｜ 2026-11-27 ｜ 适用环境：macOS ARM64、Ubuntu Linux x86_64  
> 配套文件：`bootstrap_texas_holdem.sh`（生成最小项目骨架）。  
> 建议保存位置：项目根目录 `docs/implementation_plan.md`。  
> 实施目标：先建立可重复构建、可独立开发、可验证跨语言调用的工程基础；随后实现游戏规则、交互界面与强化学习。

> 当前结构补充（2026-11-28）：Bot 策略已提取到 `crates/poker-agent`，Server 通过 `poker_agent::choose` 调用。下文 workspace 初始化示例保留原方案；当前成员和依赖以根 `Cargo.toml` 为准。

## 1. 设计决策与范围

采用多语言单仓库（Polyglot Monorepo）：一个 Git 仓库，三个语言依赖系统，一个跨语言命令入口。不要求同时安装三套完整环境才能开发某个模块。

| 决策 | 具体方案 | 原因 |
|---|---|---|
| 版本控制 | 一个 Git 仓库，默认 `main` | 保持接口、规则与训练代码的变更同步 |
| 游戏引擎 | Rust 独立 library crate | 游戏规则只实现一次，供服务器及训练复用 |
| 后端 | Rust + Axum + Tokio | HTTP API、WebSocket、异步 I/O |
| 前端 | TypeScript + React + Vite | 类型检查、组件化界面、快速开发 |
| RL | Python 3.11 + uv，PyTorch 可选依赖 | 训练框架成熟，独立管理计算环境 |
| 原生绑定 | PyO3 + maturin | Python 进程内调用 Rust 核心，无需网络序列化 |
| 依赖管理 | Cargo Workspace、uv、npm 各自独立 | 各生态分别解析和锁定依赖 |
| 统一命令 | `just` + `Justfile` | 仅编排命令，不替代依赖管理器 |
| 模型部署 | 初期 Rust 规则策略；后续评估 ONNX 或 Python 推理服务 | 避免在游戏服务器中引入训练依赖 |

上述框架、版本与接口是本方案选择的初始技术基线，并非用户已经指定的全部技术要求。当前不假定具体德州扑克变体、座位数量、下注结构或 RL 算法。默认开发目标为虚拟筹码游戏，不引入真实金钱支付与下注功能。

### 1.1 运行时架构

```mermaid
flowchart TD
    W[TypeScript Web / React] <-->|HTTP / WebSocket + JSON| S[Rust poker-server / Axum]
    S --> C[Rust poker-core]
    P[Python poker-rl / PyTorch] <-->|Native calls| B[Rust poker-python / PyO3]
    B --> C
    P -.->|Export trained policy| M[Model artifacts]
    M -.->|Future inference adapter| S
```

- Rust 服务器维护权威游戏状态（Authoritative Game State）；客户端只发送操作请求、展示允许公开的状态。
- Python 训练使用同一 Rust 核心，以便训练和真实游戏遵循完全一致的规则。
- `poker-core` 不依赖服务器、Python、前端或网络运行时。服务器不依赖 Python 绑定。
- PyO3 仅负责类型转换与调用；训练框架及训练循环由 Python 负责。
- 模型文件是训练与部署之间的交付物，不是新的语言包管理系统。

## 2. 目录结构与模块职责

以下为建议的目标结构。标注“后续”的目录/文件不在最小骨架中强行生成。

```text
texas_holdem/
├── .git/
├── .gitignore
├── Cargo.toml                    # Virtual Cargo Workspace
├── Cargo.lock                    # 运行 just lock 生成，提交 Git
├── rust-toolchain.toml            # Rust 版本与组件
├── Justfile                      # 跨语言命令入口
├── README.md
├── config/
│   └── game.json                 # 跨模块游戏配置，启动时读取
├── crates/
│   ├── poker-core/
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── cards.rs          # 后续：卡牌与牌组
│   │   │   ├── state.rs          # 后续：内部状态
│   │   │   ├── rules.rs          # 后续：规则与合法动作
│   │   │   ├── hand_eval.rs      # 后续：牌型评估
│   │   │   ├── settlement.rs     # 后续：结算
│   │   │   └── observation.rs    # 后续：玩家可见信息
│   │   ├── tests/                # 后续：集成测试
│   │   └── benches/              # 后续：性能测试
│   ├── poker-server/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs
│   │       ├── session.rs        # 后续：桌、会话
│   │       ├── protocol.rs       # 后续：消息 DTO
│   │       └── agents.rs         # 后续：策略推理入口
│   └── poker-python/
│       ├── Cargo.toml
│       ├── pyproject.toml        # maturin 构建配置，不是第二个 RL 环境
│       └── src/lib.rs            # PyO3 bindings
├── web/
│   ├── package.json
│   ├── package-lock.json         # 生成后提交 Git
│   ├── .nvmrc
│   ├── tsconfig.json
│   ├── vite.config.ts
│   ├── index.html
│   └── src/
│       ├── main.tsx
│       ├── components/           # 后续：UI 组件
│       ├── game/                 # 后续：显示逻辑
│       ├── services/             # 后续：HTTP / WebSocket
│       └── types/                # 后续：通信类型
├── rl/
│   ├── pyproject.toml            # 唯一的 RL Python 项目
│   ├── uv.lock                   # 生成后提交 Git
│   ├── .python-version
│   ├── src/poker_rl/
│   │   ├── __init__.py
│   │   ├── smoke.py
│   │   ├── env.py                # 后续：RL 环境封装
│   │   ├── agents/               # 后续：策略
│   │   ├── algorithms/           # 后续：训练算法
│   │   ├── networks/             # 后续：神经网络
│   │   ├── evaluation/           # 后续：评估
│   │   └── train.py              # 后续：训练入口
│   ├── tests/test_engine.py
│   └── configs/                  # 后续：实验配置
├── schemas/health.schema.json    # 跨语言协议契约
├── docs/
├── models/                       # 模型产物；默认忽略 Git
└── output/                       # 实验产物；默认忽略 Git
```

生成目录：根目录 `target/`、`web/node_modules/`、`web/dist/`、`rl/.venv/` 均不提交 Git。`schemas/` 只存放跨语言契约，不存放另一份游戏规则。

## 3. 安装工具与约束版本

在 MacBook 或 hkpc 分别检查：

```bash
rustc --version
cargo --version
rustup --version
uv --version
node --version
npm --version
just --version
git --version
```

| 工具 | 初始约束 | 配置位置 |
|---|---|---|
| Rust/Cargo | Rust 1.97.1（按现有截图选择） | 根 `rust-toolchain.toml` |
| Python | 3.11.x | `rl/.python-version` 与 `requires-python` |
| Node.js | 22.x，至少 22.12 | `web/.nvmrc`、`package.json#engines` |
| uv、npm、just | 记录实际使用版本，CI 中进一步锁定 | README / CI 配置 |

如果使用 nvm，进入 `web` 后执行 `nvm install 22 && nvm use 22`；如果使用其他 Node 版本管理器，选择相同版本即可。Rust 通过 rustup 安装；Python 可以用 `uv python install 3.11` 管理。macOS 可使用 `brew install just`；Ubuntu 可使用包管理器，或 `cargo install just --locked`。Linux 构建原生依赖时可能需要 `build-essential`、`pkg-config`，macOS 需要 Xcode Command Line Tools。首次构建需要网络及可用的软件包镜像。

版本策略：初始脚本固定 Rust 版本、Python 小版本范围、Node 主版本范围以及 PyTorch 版本。其余直接依赖采用受约束的版本范围，首次解析后通过三个锁文件固定具体依赖。若 Rust 1.97.1 在目标机器不可用，先确认实际安装的兼容稳定版本，再统一修改工具链文件。不要擅自改动某一台机器的项目依赖文件。

## 4. 实施步骤：从项目骨架开始

配套脚本包含全部初始配置文件、最小 Rust 服务、Python 原生模块和 TypeScript 页面。它只生成源码，不安装依赖、不创建 Git 提交、不访问网络。它拒绝覆盖非空目录（允许存在 `.git` 元数据）。

### 4.1 推荐方式：在独立目录生成并检查

```bash
# 下载 bootstrap_texas_holdem.sh 后，按实际位置修改此变量
BOOTSTRAP="$HOME/Downloads/bootstrap_texas_holdem.sh"
cd ~/Opencode
bash "$BOOTSTRAP" texas_holdem_scaffold
cd texas_holdem_scaffold
```

如需直接开始全新仓库，在该目录执行：

```bash
git init -b main
```

若要保留当前 `~/Opencode/texas_holdem` 的 Git 历史，则不要使用新仓库替换原仓库。先审核骨架，再将文件迁移到原仓库。

### 4.2 已存在 cargo new 项目的迁移（可选）

仅当原项目确实仍是刚创建的 Cargo Hello World 时使用下列步骤；若已有业务代码，请逐个文件迁移，不执行覆盖操作。以下命令在 Bash 或 Zsh 中执行。先检查原项目与新骨架的所有内容：

```bash
cd ~/Opencode/texas_holdem
git status --short
ls -la
cat Cargo.toml
cat src/main.rs
```

在确认 `crates/`、`web/`、`rl/`、`schemas/`、`docs/` 等目标文件/目录不存在，原项目无须保留的业务代码之后，备份将被移动或修改的初始文件，再迁移（`rsync` 需要已安装）：

```bash
# 手工执行，确认路径和内容后再继续
cd ~/Opencode/texas_holdem
backup=$(mktemp -d "$HOME/texas-holdem-backup.XXXXXX")
cp -R Cargo.toml src "$backup/"
if [ -f .gitignore ]; then cp .gitignore "$backup/"; fi
if [ -f Cargo.lock ]; then mv Cargo.lock "$backup/"; fi
mv src "$backup/original-src"
mv Cargo.toml "$backup/original-Cargo.toml"
# 预览；检查无意外覆盖后再执行实际复制
rsync -avn --exclude='.git' --exclude='.gitignore' ../texas_holdem_scaffold/ ./
rsync -av  --exclude='.git' --exclude='.gitignore' ../texas_holdem_scaffold/ ./
# 保留原忽略规则，并追加项目骨架的忽略规则
printf '\n# Polyglot workspace\n' >> .gitignore
cat ../texas_holdem_scaffold/.gitignore >> .gitignore
printf 'Backup: %s\n' "$backup"
git branch -M main
```

注意：先在未构建的骨架中进行迁移，不复制 `.venv`、`target` 或 `node_modules`。原 Git 元数据不变。以上仅备份即将移走的原始 Cargo 文件及忽略规则，不是完整仓库备份；如果存在其他未提交改动，应先自行提交或另行备份。

### 4.3 首次锁定、安装和构建

在最终项目根目录执行：

```bash
# 初次解析依赖，创建三个锁文件
just lock

# 按需安装，不必一次安装全部
just setup-rust
just setup-web
just setup-rl

# 统一格式化，并检查三个模块
cargo fmt --all
just check
just test
just smoke-python
```

`just lock` 的顺序不可随意颠倒：先生成根目录 `Cargo.lock`，再由 uv 解析包含 maturin 本地包的 Python 项目，最后生成 npm 锁文件。首次 `uv lock` 会解析可选训练依赖，但 `just setup-rl` 不会安装 PyTorch。若此阶段解析失败，请检查索引访问、平台约束和依赖兼容性，不要删除锁文件来掩盖问题。

未安装 `just` 时也可手动运行对应命令：

```bash
cargo generate-lockfile
(cd rl && uv lock)
(cd web && npm install --package-lock-only)
cargo fetch --locked
(cd rl && uv sync --locked)
npm --prefix web ci
```

## 5. Rust 依赖管理：Cargo Workspace

根 `Cargo.toml` 使用虚拟工作空间（Virtual Workspace），不再将根目录作为一个二进制 crate。

```toml
[workspace]
members = ["crates/poker-core", "crates/poker-server", "crates/poker-python"]
default-members = ["crates/poker-core", "crates/poker-server"]
resolver = "3"

[workspace.package]
version = "0.1.0"
edition = "2024"

[workspace.dependencies]
poker-core = { path = "crates/poker-core" }
serde = { version = "1", features = ["derive"] }
```

各子 crate 在自身 `Cargo.toml` 声明依赖；共用依赖可通过 `*.workspace = true` 继承。不要为了集中版本，把所有依赖都加给每个 crate。

```bash
# 按 crate 添加依赖（后续有明确需求时才添加）
cargo add -p poker-core rand
cargo add -p poker-core rayon
cargo add -p poker-server serde_json
cargo add -p poker-core --dev proptest

# 日常开发
cargo check --locked -p poker-core
cargo test --locked -p poker-core
cargo run --locked -p poker-server
cargo build --release --locked -p poker-server
cargo tree -p poker-core

# 有意识更新依赖并审查 Cargo.lock
cargo update -p rand
```

`default-members` 排除 Python 绑定，因此在根目录执行默认构建不需要 Python。`cargo build --workspace` 会尝试所有 crate；Python 扩展的可导入性仍须通过 maturin/uv 构建及 Python 测试验证。所有成员共享根 `Cargo.lock` 和默认 `target/`；这不表示每个依赖的所有 feature 或编译模式都共用同一编译产物。锁文件共享也不表示运行服务器就会编译 Python 绑定。

初期不强制 `lto`、`target-cpu=native` 或 `codegen-units=1`。先用 Release 模式做基准测试，再根据实测瓶颈决定优化参数。

## 6. Python 依赖管理：uv 与原生扩展

`rl/pyproject.toml` 管理 RL 的运行依赖、训练可选依赖和开发依赖；`crates/poker-python/pyproject.toml` 仅作为构建 Python 原生包的元数据。两者不是两个独立虚拟环境。只在 `rl/` 执行 `uv sync`，不在绑定 crate 创建第二套 `.venv`。

```toml
[project]
name = "poker-rl"
version = "0.1.0"
requires-python = ">=3.11,<3.12"
dependencies = ["poker-engine", "numpy>=2,<3"]

[project.optional-dependencies]
train = ["torch==2.9.1", "tensorboard>=2,<3"]

[dependency-groups]
dev = ["pytest>=8,<10", "ruff>=0.11,<1"]

[tool.uv.sources]
poker-engine = { path = "../crates/poker-python", editable = true }
torch = [{ index = "pytorch-cu128", marker = "sys_platform == 'linux' and platform_machine == 'x86_64'" }]

[[tool.uv.index]]
name = "pytorch-cu128"
url = "https://download.pytorch.org/whl/cu128"
explicit = true
```

完整文件还包含 Hatchling 构建系统、`src` 布局声明和两种目标平台的 `tool.uv.environments`。配套脚本已提供。`poker-engine` 的 Rust 依赖仍由 Cargo 管理，而不是由 uv 解析；uv 调用 maturin 构建扩展并将其装入 `rl/.venv`。

```bash
cd rl
# 基础开发环境（包括 dev 组）
uv sync --locked
# 训练环境
uv sync --locked --extra train
# 在已有训练环境运行命令，保留 train extra
uv run --locked --extra train python -c 'import torch; print(torch.__version__)'
# 仅使用已经同步好的环境，不自动改变安装内容
uv run --locked --no-sync python -m poker_rl.smoke
# 后续按需添加依赖
uv add gymnasium
uv add pettingzoo
uv add --dev hypothesis
uv add --optional train tqdm
# 查看与更新
uv tree
uv lock --upgrade-package numpy
```

注意：uv 默认精确同步环境。运行不含 `--extra train` 的 `uv sync` 或自动同步的 `uv run` 可能移除先前安装的训练依赖。训练任务使用 `--extra train` 或先明确同步再 `--no-sync`，不要依赖环境中恰好存在的包。

### 6.1 PyO3 与 maturin

Rust crate 使用 `pyo3` 0.23.5 版本系列；这不是追求最新版，而是选择明确的 Bound API 作为示例。`poker-python/Cargo.toml` 的 `[lib]` 配置：

```toml
[lib]
name = "poker_engine"
crate-type = ["cdylib"]

[dependencies]
poker-core.workspace = true
pyo3 = "0.23.5"
```

绑定 crate 的 `pyproject.toml`：

```toml
[build-system]
requires = ["maturin>=1.8,<2"]
build-backend = "maturin"

[project]
name = "poker-engine"
version = "0.1.0"
requires-python = ">=3.11,<3.12"

[tool.maturin]
bindings = "pyo3"
module-name = "poker_engine"
features = ["pyo3/extension-module"]
locked = true
```

扩展包发行名称为 `poker-engine`，Python 导入名称为 `poker_engine`。Rust 原生模块名必须与 `#[pymodule]` 一致。`locked = true` 确保 maturin 不擅自修改根 Cargo 锁文件。

编辑安装（Editable Installation）不会自动重新编译 Rust。修改核心规则、绑定或 Rust 依赖后，执行：

```bash
# 从根目录执行其一，按当前环境选择
just rebuild-python
just rebuild-train
just smoke-python
```

必要时显式刷新：`cd rl && uv sync --locked --reinstall-package poker-engine --refresh-package poker-engine`；如需保留训练环境，再追加 `--extra train`。重新启动已经加载旧动态库的 Python 进程。

## 7. TypeScript 依赖管理：npm

`web/` 是唯一的 npm 项目。无需在根目录创建 `package.json`，也无需 npm Workspace（除非以后确实增加多个独立 JS 包）。

```bash
cd web
npm ci                    # 按 package-lock.json 安装
npm install zustand       # 需要状态管理时再添加
npm install -D vitest     # 需要前端单元测试时再添加
npm uninstall zustand
npm run check
npm run build
npm run dev
```

前端仅依赖 HTTP/WS 协议，不依赖 Cargo 或 Python 包。`vite.config.ts` 已配置开发代理：浏览器访问 `/api/*`，Vite 转发到本机 `127.0.0.1:3000`。`/ws` 代理已预留，但骨架没有实现 WebSocket 服务。生产环境使用同源反向代理或 Rust 提供 `web/dist` 静态文件，不能直接把 Vite 开发服务器作为正式部署方案。

## 8. 统一开发工作流与验收

| 任务 | 根目录命令 | 前置条件 |
|---|---|---|
| 生成/更新锁文件 | `just lock` | 三个包管理器、网络 |
| 后端依赖 | `just setup-rust` | Cargo.lock |
| 前端依赖 | `just setup-web` | package-lock.json |
| 基础 Python 依赖 | `just setup-rl` | uv.lock、Rust 工具链 |
| 训练依赖 | `just setup-train` | uv.lock、Rust 工具链、兼容设备 |
| 启动后端 | `just server` | Cargo.lock |
| 启动前端 | `just web` | 已 npm ci |
| Python 联通 | `just smoke-python` | 已 uv sync |
| 更新原生扩展 | `just rebuild-python` / `just rebuild-train` | 选择对应环境 |
| 检查 | `just check` | 已安装基础依赖 |
| 测试 | `just test` | 已安装基础依赖 |
| 构建发布产物 | `just build` | Rust、前端依赖 |

### 8.1 最小端到端联通测试（阶段 0 必做）

终端 A：`just server`。终端 B：`just web`。终端 C：

```bash
curl -fsS http://127.0.0.1:3000/api/health
curl -fsS http://127.0.0.1:5173/api/health
just smoke-python
```

预期两个 HTTP 请求均返回 `{"protocol_version":1}`；Python 打印 `Rust protocol version: 1`。打开浏览器 `http://127.0.0.1:5173`，页面应显示相同的 Rust 协议版本。Rust 核心单元测试、Python 导入测试以及前端 TypeScript 构建均应通过。这里的 `protocol_version` 是用于验证跨语言联通的测试函数，不代表游戏规则、多人会话或策略训练已完成。

首次成功后提交三个锁文件：

```bash
git status --short
git add .
git diff --cached --stat
git commit -m "Initialize polyglot game workspace"
```

另一台机器通过 Git 克隆后，按需执行 `just setup-rust`、`just setup-web`、`just setup-rl` 或 `just setup-train`。不需要重新运行 `just lock`。

## 9. 跨语言接口与后续游戏实现要求

### 9.1 Rust 游戏核心（唯一规则来源）

先定义适用于具体规则变体的 `GameConfig`、`GameState`、`PlayerId`、`Action`、`PlayerView` 和 `Transition`，将状态转移与网络层分离。初始接口方向（待实现，不属于现成骨架）：

```rust
// Conceptual interface; type definitions are future work.
impl Game {
    pub fn reset(&mut self, seed: u64) -> Result<(), GameError> { /* ... */ }
    pub fn legal_actions(&self, player: PlayerId) -> Vec<ActionSpec> { /* ... */ }
    pub fn step(&mut self, player: PlayerId, action: Action)
        -> Result<Transition, GameError> { /* ... */ }
    pub fn observation(&self, player: PlayerId) -> PlayerView { /* ... */ }
}
```

正式实现应使用可重现的随机数种子（测试/训练），真实对局的随机状态和对手私有信息不能暴露给客户端。规则测试覆盖洗牌唯一性、合法动作、回合顺序、筹码守恒、边池及结算（若所选变体适用）、平局和极端状态。以明确的规则规范作为验收依据。

### 9.2 TypeScript ↔ Rust 服务器

- HTTP 用于健康检查、创建/加入会话等低频请求；WebSocket 用于实时对局事件和玩家动作。
- 定义 `protocol_version`、`game_id`、`state_version`、`request_id` 等字段；服务端验证动作和状态版本，避免重复执行及过期操作。
- 每个玩家只能接收自身的 `PlayerView`；不得将完整内部 `GameState` 序列化至浏览器后再隐藏对手手牌。
- Rust 定义传输对象（DTO）；`schemas/` 保存协议契约。初期手工维护 TypeScript 类型并做契约测试，后期再选用生成器，不能只靠 TypeScript 静态类型验证网络 JSON。

### 9.3 Python ↔ Rust 游戏引擎

先实现单环境 `reset/step/observe/legal_actions`，再设计批量环境（Batched Environment）。以下是目标 Python 接口（未实现）：

```python
from poker_engine import PokerEnv

env = PokerEnv(num_players=2)
env.reset(seed=42)
view = env.observe(player_id=0)
# action 由策略生成，player_id 必须对应当前行动者
transition = env.step(player_id=0, action=action)
```

多智能体游戏优先考虑 PettingZoo AEC 或自定义回合制接口；若封装为 Gymnasium 单智能体环境，必须明确其余玩家策略和环境步进的语义。观察量（Observation）、合法动作掩码（Action Mask）、奖励（Reward）、终止条件和玩家身份均需版本化。训练以固定规则和动作编码为前提；不要一边更改规则，一边直接比较不同版本训练结果。

当采样成为瓶颈时，增加 `reset_batch/step_batch`、连续 NumPy 数组、Rust 侧并行处理；评估 Python/Rust 边界开销、内存复制、GIL 释放、CPU 核数及 GPU 批量推理。先通过测试与 profiling 找到瓶颈，再引入 Rayon 或其他并行方案。

### 9.4 策略交付

训练阶段保存权重、网络结构、观察编码版本、动作编码版本、随机种子、训练配置及代码 commit SHA。部署阶段先保留 Rust 规则策略接口，再选择 ONNX 或独立 Python 推理服务；使用同一批输入对比导出前后输出，验证合法动作掩码和推理一致性。Rust 后端不应为普通游戏启动安装完整 RL 环境。

## 10. MacBook / hkpc 的开发与依赖隔离

| 设备 | 推荐工作 | 安装范围 |
|---|---|---|
| MacBook Air M4 | Rust、TypeScript、Python 小规模调试 | Rust + npm；需要时 uv 基础或 train extra |
| hkpc Ubuntu x86_64 / NVIDIA GPU | 仿真、RL 训练、性能测试 | Rust + uv train extra；需要 UI 时再安装 npm |

当前训练基线选择 PyTorch 2.9.1：Linux x86_64 从 CUDA 12.8 索引安装，macOS 从 PyPI 安装适用的 ARM64 wheel。此选择适用于当前两台机器的规划，并非对所有平台的兼容承诺。首次训练前验证：

```bash
cd rl
uv sync --locked --extra train
uv run --locked --extra train python -c 'import torch; print(torch.__version__, torch.version.cuda, torch.cuda.is_available(), torch.backends.mps.is_available())'
```

hkpc 还应执行 `nvidia-smi`，必要时做实际 GPU 张量运算。macOS 使用 CPU 或可用的 MPS，不安装 CUDA wheel。PyTorch wheel 所用 CUDA 运行时与系统 `nvcc` 版本不必完全相同，实际驱动兼容性及 GPU 运算必须另行核验。

Git Worktree 建议每个工作树保留独立 `target`、`.venv`、`node_modules`（按需创建）。可以共享 Cargo 的 registry/git 下载缓存、uv 下载缓存和 npm 下载缓存；不直接共享不同架构机器的编译产物或虚拟环境。普通前端 Worktree 不执行 `uv sync`，也不安装 torch。单纯 Rust 开发不执行 npm 安装。不要把整个虚拟环境同步到 NAS 或另一架构机器。需要远程访问开发服务器时，可通过 SSH 端口转发：

```bash
ssh -L 5173:127.0.0.1:5173 -L 3000:127.0.0.1:3000 hkpc
```

前提是 hkpc 上已经启动相应服务，并且本地端口未被占用。默认服务绑定回环地址，不直接公开至互联网。

## 11. 依赖维护规范与 CI

| 依赖类型 | 声明文件 | 锁文件 | 安装/构建命令 |
|---|---|---|---|
| Rust | 根及各 crate 的 Cargo.toml | 根 Cargo.lock | cargo build --locked |
| Python | rl/pyproject.toml；绑定构建 pyproject.toml | rl/uv.lock | uv sync --locked |
| TypeScript | web/package.json | web/package-lock.json | npm ci |

依赖升级必须显式执行各包管理器的更新命令，审查锁文件差异，完成受影响模块的测试后再提交。不要手工编辑锁文件。避免使用系统全局 pip 安装项目依赖或使用 `npm install -g` 管理项目包。Python PEP 517 构建依赖（如 maturin、Hatchling）使用范围约束；应用的 uv.lock 不保证隔离构建环境中的所有构建工具版本完全固定。若需要严格逐位复现，另行锁定构建依赖、编译器、系统库与运行时版本。

后续 CI 采用独立任务：Rust (`cargo fmt`/`clippy`/`test`)、Web (`npm ci`/`check`/`build`)、Native+Python (`uv sync --locked`/`pytest`/联通测试)。Python CI 不默认安装 torch；GPU 训练测试单独运行。CI 与本地都检查锁文件是否发生非预期变更。

Git 提交源码、manifest、锁文件、工具链配置、协议契约、实验配置、文档和测试。模型权重、运行日志、缓存、输出目录默认不提交；大型产物通过 NAS、对象存储或后续 DVC 管理，以元数据和哈希关联具体模型。

## 12. 实施路线与验收清单

| 阶段 | 实施内容 | 通过条件 |
|---|---|---|
| 0 工程基础 | 生成骨架、锁文件、依赖安装、三语言联通 | 第 8.1 节全部通过；锁文件提交 Git |
| 1 核心规则 | 确定游戏变体，实现规则、状态、牌型、结算 | Rust 测试覆盖边界；相同种子/动作可重放 |
| 2 服务与 UI | HTTP/WS、会话、玩家视图、交互组件 | 两个客户端可完成测试对局；隐私隔离与非法动作测试通过 |
| 3 Python 环境 | PyO3 原生接口、RL 回合语义、环境测试 | Python 与 Rust 同种子同动作得到相同公开结果；掩码正确 |
| 4 策略训练 | 规则/随机基线、自博弈、策略训练、评估 | 有可复现基线、训练配置和独立评估报告 |
| 5 性能优化 | 批量环境、并行采样、GPU 推理 | 报告基准吞吐量、延迟、内存及 CPU/GPU 利用率；正确性无回归 |
| 6 策略部署 | 模型导出、推理适配、版本管理 | 推理一致性和游戏集成测试通过，服务器不依赖训练环境 |

给开发 Agent 的执行约束：按上述顺序实施；阶段 0 不写完整游戏、不引入数据库、Docker、微服务或大型 RL 框架。不要重新初始化现有 Git 仓库；不要在错误目录创建第二个 Python 或 npm 项目；不要为前端改动安装 GPU 依赖。每一阶段报告变更文件、执行命令、实际测试结果、未完成项及任何偏离本方案的技术决策。未实际运行的测试不得标记为通过。

## 13. 已完成的验证与限制

配套脚本已在当前生成环境执行：Bash 语法检查通过；成功生成骨架；所有 TOML、JSON、Python 文件通过语法解析；重复执行时拒绝覆盖非空目录。当前环境未提供 Cargo/rustc，且没有进行在线依赖解析或安装，因此尚未执行 Cargo 编译、maturin 扩展构建、uv 锁定、npm 构建、真实联通或 GPU 测试。三个锁文件必须在有网络的目标环境首次生成并经实际验证。本方案与脚本不等于已经完成或部署的游戏项目。

## 14. 官方技术参考

以下文档用于核查工作空间、可编辑依赖、原生构建、平台索引与前端工具链；具体项目配置和代码为本方案设计。

- Cargo Workspace: https://doc.rust-lang.org/cargo/reference/workspaces.html
- Cargo resolver: https://doc.rust-lang.org/cargo/reference/resolver.html
- uv 项目依赖: https://docs.astral.sh/uv/concepts/projects/dependencies/
- uv 项目布局: https://docs.astral.sh/uv/concepts/projects/layout/
- uv 缓存和原生扩展重建: https://docs.astral.sh/uv/concepts/cache/
- uv 与 PyTorch: https://docs.astral.sh/uv/guides/integration/pytorch/
- maturin 配置: https://www.maturin.rs/config.html
- maturin 开发: https://www.maturin.rs/local_development
- Vite 工具链要求: https://vite.dev/guide/
- npm ci: https://docs.npmjs.com/cli/commands/npm-ci

## 共享游戏配置

仓库根目录 `config/game.json` 是 Rust、Web 和 RL 的统一参数源。当前默认 5 人，允许 2—8 人；小盲注 10，大盲注 20，每人初始筹码 5,000，行动时限 60 秒。规则集保持 `NLHE-ST-FIXED-v1.2.0`。Rust 核心接收已校验的配置快照；服务器启动时读取文件，Web 通过 `GET /api/config` 获取服务器配置，RL 通过 `poker_rl.config.load_config()` 调用原生绑定读取。修改后重启进程并刷新网页，无需为参数修改重新构建。启动参数见 [服务器协议说明](poker_server_protocol.md#shared-game-configuration)。
